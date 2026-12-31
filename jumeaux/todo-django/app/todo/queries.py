"""Lectures et droits, communs aux pages et à l'API.

Chaque lecture part des droits de l'utilisateur (`Member`) : une liste
inaccessible et une liste inexistante donnent la même réponse, 404.

Ces lectures servent toutes les pages : elles sont écrites en SQL, toujours
paramétré. L'ORM recompilerait chaque requête à chaque page, pour plus de temps
que PostgreSQL n'en met à y répondre. Les écritures, elles, passent par l'ORM.
"""

import re
from datetime import UTC, date, datetime
from typing import NamedTuple

from django.core.exceptions import BadRequest, PermissionDenied
from django.db import connection
from django.http import Http404

from .models import Role, Task

PAGE_SIZE = 50
TODAY_LIMIT = 200
_EPOCH = date(1970, 1, 1).toordinal()

_ID = re.compile(r"[0-9]{1,18}")
_CURSOR = re.compile(r"(-?[0-9]{1,9}|[0-9]{10})\.([0-9]{1,18})")


def today():
    return datetime.now(UTC).date()


def day_rank(day):
    """Même calcul que la colonne `due_rank`."""
    return day.toordinal() - _EPOCH


class Access(NamedTuple):
    list_id: int
    name: str
    role: str

    @property
    def can_write(self):
        return self.role != Role.READ

    @property
    def is_owner(self):
        return self.role == Role.OWNER

    def require_write(self):
        if not self.can_write:
            raise PermissionDenied

    def require_owner(self):
        if not self.is_owner:
            raise PermissionDenied


def fetch(sql, *params):
    with connection.cursor() as cursor:
        cursor.execute(sql, params)
        return cursor.fetchall()


def token_user(digest):
    rows = fetch("SELECT user_id FROM api_tokens WHERE digest = %s", digest)
    return rows[0][0] if rows else None


def list_access(user_id, list_id):
    rows = fetch(
        """
        SELECT l.id, l.name, m.role
        FROM members m JOIN lists l ON l.id = m.list_id
        WHERE m.list_id = %s AND m.user_id = %s
        """,
        list_id, user_id,
    )  # fmt: skip
    if not rows:
        raise Http404
    return Access(*rows[0])


def task_access(user_id, task_id):
    """-> (tâche, droits sur sa liste)."""
    rows = fetch(
        """
        SELECT l.id, l.name, m.role, t.title, t.due, t.priority
        FROM tasks t
        JOIN members m ON m.list_id = t.list_id AND m.user_id = %s
        JOIN lists l ON l.id = t.list_id
        WHERE t.id = %s
        """,
        user_id, task_id,
    )  # fmt: skip
    if not rows:
        raise Http404
    list_id, name, role, title, due, priority = rows[0]
    task = Task(id=task_id, list_id=list_id, title=title, due=due, priority=priority)
    return task, Access(list_id, name, role)


class Filters(NamedTuple):
    done: bool | None = None
    tag_id: int | None = None
    cursor: tuple[int, int] | None = None

    @classmethod
    def parse(cls, params):
        """Lit ?done, ?tag_id et ?cursor ; une valeur mal formée est une requête invalide."""
        done, tag_id, cursor = (params.get(k) or None for k in ("done", "tag_id", "cursor"))
        if done is not None:
            if done not in ("true", "false"):
                raise BadRequest("invalid_done")
            done = done == "true"
        if tag_id is not None:
            if not _ID.fullmatch(tag_id):
                raise BadRequest("invalid_tag_id")
            tag_id = int(tag_id)
        if cursor is not None:
            match = _CURSOR.fullmatch(cursor)
            if not match or int(match[1]) > 2_147_483_647:
                raise BadRequest("invalid_cursor")
            cursor = int(match[1]), int(match[2])
        return cls(done, tag_id, cursor)

    def query(self, **changes):
        """La chaîne de requête de ces filtres, modifiés par `changes`."""
        values = self._replace(**changes)
        parts = []
        if values.done is not None:
            parts.append("done=true" if values.done else "done=false")
        if values.tag_id is not None:
            parts.append(f"tag_id={values.tag_id}")
        if values.cursor is not None:
            parts.append(f"cursor={format_cursor(values.cursor)}")
        return "?" + "&".join(parts) if parts else ""


def format_cursor(cursor):
    return f"{cursor[0]}.{cursor[1]}"


class TaskRow(NamedTuple):
    id: int
    title: str
    done: bool
    due: date | None
    priority: str
    due_rank: int
    tag_ids: list[int]


def task_page(list_id, filters):
    """-> (50 tâches au plus, curseur de la page suivante ou None)."""
    join, where, params = "", "t.list_id = %s", [list_id]
    if filters.done is not None:
        where += " AND t.done = %s"
        params.append(filters.done)
    if filters.tag_id is not None:
        join = "JOIN task_tags f ON f.task_id = t.id"
        where += " AND f.tag_id = %s"
        params.append(filters.tag_id)
    if filters.cursor is not None:
        where += " AND (t.due_rank, t.id) > (%s, %s)"
        params += filters.cursor
    rows = fetch(
        f"""
        SELECT t.id, t.title, t.done, t.due, t.priority, t.due_rank,
               ARRAY(SELECT tag_id FROM task_tags WHERE task_id = t.id ORDER BY tag_id)
        FROM tasks t {join}
        WHERE {where}
        ORDER BY t.due_rank, t.id
        LIMIT {PAGE_SIZE + 1}
        """,
        *params,
    )
    rows = [TaskRow(*row) for row in rows]
    if len(rows) <= PAGE_SIZE:
        return rows, None
    rows.pop()
    return rows, (rows[-1].due_rank, rows[-1].id)


def dashboard(user_id):
    """-> [(id, nom, ouvertes, en retard, terminées)], comptées dans l'index seul."""
    return fetch(
        """
        SELECT l.id, l.name, c.open, c.late, c.done
        FROM members m
        JOIN lists l ON l.id = m.list_id
        CROSS JOIN LATERAL (
            SELECT count(*) FILTER (WHERE NOT t.done) AS open,
                   count(*) FILTER (WHERE NOT t.done AND t.due_rank < %s) AS late,
                   count(*) FILTER (WHERE t.done) AS done
            FROM tasks t WHERE t.list_id = m.list_id
        ) c
        WHERE m.user_id = %s
        ORDER BY l.name, l.id
        """,
        day_rank(today()), user_id,
    )  # fmt: skip


def user_lists(user_id):
    return fetch(
        """
        SELECT l.id, l.name, m.role
        FROM members m JOIN lists l ON l.id = m.list_id
        WHERE m.user_id = %s
        ORDER BY l.name, l.id
        """,
        user_id,
    )


def due_today(user_id):
    return fetch(
        f"""
        SELECT t.id, t.title, t.due, t.priority, l.id, l.name
        FROM members m
        JOIN lists l ON l.id = m.list_id
        JOIN tasks t ON t.list_id = m.list_id
        WHERE m.user_id = %s AND NOT t.done AND t.due_rank <= %s
        ORDER BY t.due_rank, t.id
        LIMIT {TODAY_LIMIT}
        """,
        user_id, day_rank(today()),
    )  # fmt: skip


def list_tags(list_id):
    sql = 'SELECT id, name FROM tags WHERE list_id = %s ORDER BY name COLLATE "fr-x-icu", id'
    return dict(fetch(sql, list_id))


def tag_names(tag_ids):
    if not tag_ids:
        return {}
    return dict(fetch("SELECT id, name FROM tags WHERE id = ANY(%s)", list(tag_ids)))


def task_tags(task_id):
    return fetch(
        """
        SELECT g.id, g.name
        FROM task_tags j JOIN tags g ON g.id = j.tag_id
        WHERE j.task_id = %s
        ORDER BY g.id
        """,
        task_id,
    )


def list_members(list_id):
    return fetch(
        """
        SELECT u.id, u.email, m.role
        FROM members m JOIN users u ON u.id = m.user_id
        WHERE m.list_id = %s
        ORDER BY m.role <> 'owner', u.email
        """,
        list_id,
    )
