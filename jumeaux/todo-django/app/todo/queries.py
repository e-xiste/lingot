"""Lectures et droits, communs aux pages et à l'API.

Chaque lecture part des droits de l'utilisateur (`Member`) : une liste
inaccessible et une liste inexistante donnent la même réponse, 404.
"""

import re
from datetime import UTC, date, datetime
from typing import NamedTuple

from django.contrib.postgres.expressions import ArraySubquery
from django.core.exceptions import BadRequest, PermissionDenied
from django.db.models import Count, F, OuterRef, Q
from django.http import Http404

from .models import List, Member, Role, Tag, Task, TaskTag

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


def list_access(user_id, list_id):
    row = (
        Member.objects.filter(user_id=user_id, list_id=list_id)
        .values_list("list_id", "list__name", "role")
        .first()
    )
    if row is None:
        raise Http404
    return Access(*row)


def task_access(user_id, task_id):
    """-> (tâche, droits sur sa liste)."""
    row = (
        Member.objects.filter(user_id=user_id, list__task=task_id)
        .values_list(
            "list_id", "list__name", "role",
            "list__task__title", "list__task__due", "list__task__priority",
        )
        .first()
    )  # fmt: skip
    if row is None:
        raise Http404
    title, due, priority = row[3:]
    return Task(id=task_id, list_id=row[0], title=title, due=due, priority=priority), Access(*row[:3])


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


_TASK_ROWS = Task.objects.annotate(
    tag_ids=ArraySubquery(TaskTag.objects.filter(task=OuterRef("pk")).order_by("tag_id").values("tag_id"))
).order_by("due_rank", "id")


def task_page(list_id, filters):
    """-> (50 tâches au plus, curseur de la page suivante ou None)."""
    rows = _TASK_ROWS.filter(list_id=list_id)
    if filters.done is not None:
        rows = rows.filter(done=filters.done)
    if filters.tag_id is not None:
        rows = rows.filter(tasktag__tag_id=filters.tag_id)
    if filters.cursor is not None:
        rank, last_id = filters.cursor
        # `due_rank >= rank` borne le parcours de l'index ; le second terme départage.
        rows = rows.filter(Q(due_rank__gt=rank) | Q(id__gt=last_id), due_rank__gte=rank)
    rows = [TaskRow(*row) for row in rows.values_list(*TaskRow._fields)[: PAGE_SIZE + 1]]
    if len(rows) <= PAGE_SIZE:
        return rows, None
    rows.pop()
    return rows, (rows[-1].due_rank, rows[-1].id)


def dashboard(user_id):
    is_open = Q(task__done=False)
    return (
        List.objects.filter(member__user_id=user_id)
        .annotate(
            open=Count("task", filter=is_open),
            late=Count("task", filter=is_open & Q(task__due_rank__lt=day_rank(today()))),
            done=Count("task", filter=Q(task__done=True)),
        )
        .order_by("name", "id")
        .values_list("id", "name", "open", "late", "done")
    )


def user_lists(user_id):
    return (
        Member.objects.filter(user_id=user_id)
        .order_by("list__name", "list_id")
        .values_list("list_id", "list__name", "role")
    )


def due_today(user_id):
    return (
        Task.objects.filter(
            list__member__user_id=user_id, done=False, due_rank__lte=day_rank(today())
        )
        .order_by("due_rank", "id")
        .values_list("id", "title", "due", "priority", "list_id", "list__name")[:TODAY_LIMIT]
    )


def list_tags(list_id):
    return dict(Tag.objects.filter(list_id=list_id).order_by("name").values_list("id", "name"))


def task_tags(task_id):
    return list(
        TaskTag.objects.filter(task_id=task_id).order_by("tag_id").values_list("tag_id", "tag__name")
    )


def list_members(list_id):
    return (
        Member.objects.filter(list_id=list_id)
        .annotate(is_owner=Q(role=Role.OWNER))
        .order_by("-is_owner", F("user__email").asc())
        .values_list("user_id", "user__email", "role")
    )


def tag_names(tag_ids):
    if not tag_ids:
        return {}
    return dict(Tag.objects.filter(id__in=tag_ids).values_list("id", "name"))
