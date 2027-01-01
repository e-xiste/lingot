"""Lectures, en SQL préparé sur la connexion de Django. Aucune ne dépend du nombre de lignes affichées."""

import json

from django.db import OperationalError, connection
from psycopg import ClientCursor
from psycopg import Cursor as ServerCursor
from psycopg.rows import namedtuple_row

from .rules import NotFound, encode_cursor

NOTE = """n.id, n.notebook_id, n.title, n.body, n.version, n.created_at, n.updated_at, n.pinned,
 n.remind_on, n.keywords, n.attachment_count, a.email, a.name"""
FULL = (NOTE, "JOIN users a ON a.id = n.author_id")
ROW = ("n.id, n.title, n.updated_at, n.pinned, n.remind_on, n.keywords", "")  # lignes des pages
TEXT = r"lower(n.title || E'\n' || n.body)"


def fetch(sql, params=(), generic=True):
    """`generic=False` : valeurs échappées dans le texte par psycopg, pour un plan qui en tient compte."""
    connection.ensure_connection()
    with connection.wrap_database_errors:
        kind = ServerCursor if generic else ClientCursor
        with kind(connection.connection, row_factory=namedtuple_row) as cursor:
            return cursor.execute(sql, params, prepare=generic).fetchall()


def first(sql, params=()):
    rows = fetch(sql, params)
    return rows[0] if rows else None


def _account(sql, digest):
    """Première requête de chaque appel : rouvre la connexion si PostgreSQL a redémarré."""
    try:
        return first(sql, (digest,))
    except OperationalError:
        connection.close()
        return first(sql, (digest,))


def user_of_session(digest):
    return _account(
        "SELECT u.id, u.email, u.name FROM sessions s JOIN users u ON u.id = s.user_id"
        " WHERE s.key = %s AND s.expires_at > now()",
        digest,
    )


def user_of_token(digest):
    return _account(
        "SELECT u.id, u.email, u.name FROM api_tokens t JOIN users u ON u.id = t.user_id"
        " WHERE t.key = %s",
        digest,
    )


# Carnets et membres

NOTEBOOK = "b.id, b.name, b.created_at, b.note_count, m.role"


def notebooks(user_id):
    return fetch(
        f"SELECT {NOTEBOOK} FROM members m JOIN notebooks b ON b.id = m.notebook_id"
        " WHERE m.user_id = %s::bigint ORDER BY b.name, b.id",
        (user_id,),
    )


def notebook(user_id, notebook_id):
    row = first(
        f"SELECT {NOTEBOOK}, b.is_large, b.keyword_counts"
        " FROM members m JOIN notebooks b ON b.id = m.notebook_id"
        " WHERE m.notebook_id = %s::bigint AND m.user_id = %s::bigint",
        (notebook_id, user_id),
    )
    if not row:
        raise NotFound
    return row


def members(notebook_id, user_id=None):
    only = "" if user_id is None else " AND m.user_id = %s::bigint"
    return fetch(
        "SELECT m.user_id, u.email, u.name, m.role FROM members m JOIN users u ON u.id = m.user_id"
        f" WHERE m.notebook_id = %s::bigint{only} ORDER BY m.role <> 'owner', u.email",
        (notebook_id,) if user_id is None else (notebook_id, user_id),
    )


# Notes


def note(user_id, note_id):
    row = first(
        f"SELECT {FULL[0]}, m.role, b.name AS notebook_name, b.is_large"
        f" FROM notes n {FULL[1]} JOIN notebooks b ON b.id = n.notebook_id"
        " JOIN members m ON m.notebook_id = n.notebook_id AND m.user_id = %s::bigint"
        " WHERE n.id = %s::bigint",
        (user_id, note_id),
    )
    if not row:
        raise NotFound
    return row


def _page(rows, limit, key):
    if len(rows) <= limit:
        return rows, None
    return rows[:limit], encode_cursor(*key(rows[limit - 1]))


def notes_of(book, pinned, keyword, limit, after, select=FULL):
    """Les notes d'un carnet (3.5)."""
    columns, author = select
    where, params, generic = ["n.notebook_id = %s::bigint"], [book.id], True
    if pinned:
        where.append("n.pinned")
    if after:
        where.append("(n.pinned, n.updated_at, n.id) < (%s, %s, %s::bigint)")
        params += after
    source = "notes n"
    if keyword is not None:
        count = json.loads(book.keyword_counts).get(keyword)
        if not count:
            return [], None
        generic = False
        where.append("n.keywords @> ARRAY[%s]::text[]")
        params.append(keyword)
        # Grand carnet : parcours ordonné si le mot est fréquent, index GIN s'il est rare.
        if book.is_large and 2 * count * count < limit * book.note_count:
            source = "found n"
    order = "ORDER BY n.pinned DESC, n.updated_at DESC, n.id DESC LIMIT %s::int"
    conditions = " AND ".join(where)
    if source == "found n":
        sql = (
            f"WITH found AS MATERIALIZED (SELECT * FROM notes n WHERE n.is_large AND {conditions})"
            f" SELECT {columns} FROM found n {author} {order}"
        )
    else:
        sql = f"SELECT {columns} FROM notes n {author} WHERE {conditions} {order}"
    rows = fetch(sql, (*params, limit + 1), generic)
    return _page(rows, limit, lambda n: ("n", n.pinned, n.updated_at, n.id))


def reminders(user_id, limit, after, select=FULL):
    columns, author = select
    beyond, params = "", [user_id]
    if after:
        beyond = "AND (n.remind_on, n.id) > (%s, %s::bigint)"
        params = [*after, user_id]
    rows = fetch(
        f"""SELECT {columns} FROM members m CROSS JOIN LATERAL (
              SELECT * FROM notes n WHERE n.notebook_id = m.notebook_id
              AND n.remind_on IS NOT NULL {beyond}
              ORDER BY n.remind_on, n.id LIMIT %s::int) n {author}
            WHERE m.user_id = %s::bigint ORDER BY n.remind_on, n.id LIMIT %s::int""",
        (*params[:-1], limit + 1, user_id, limit + 1),
    )
    return _page(rows, limit, lambda n: ("r", n.remind_on, n.id))


def _like(word):
    return "%" + word.replace("\\", "\\\\").replace("%", "\\%").replace("_", "\\_") + "%"


def search(user_id, words, limit, after, select=FULL):
    """Petits carnets : lecture directe de leurs notes. Grand carnet : d'abord les notes les plus
    récentes, qui suffisent pour un mot fréquent, sinon l'index de trigrammes."""
    columns, author = select
    books = fetch(
        "SELECT b.id, b.is_large FROM members m JOIN notebooks b ON b.id = m.notebook_id"
        " WHERE m.user_id = %s::bigint",
        (user_id,),
    )
    match = " AND ".join([f"{TEXT} LIKE %s"] * len(words))
    likes = [_like(w) for w in words]
    beyond = " AND (n.updated_at, n.id) < (%s, %s::bigint)" if after else ""
    after = after or ()
    order = "ORDER BY n.updated_at DESC, n.id DESC LIMIT %s::int"
    limit += 1
    recent = 100 * limit

    small = [b.id for b in books if not b.is_large]
    rows = small and fetch(
        f"SELECT {columns} FROM notes n {author}"
        f" WHERE n.notebook_id = ANY(%s::bigint[]){beyond} AND {match} {order}",
        (small, *after, *likes, limit),
    )
    for book in books:
        if not book.is_large:
            continue
        found = fetch(
            f"SELECT {columns} FROM (SELECT * FROM notes n WHERE n.is_large"
            f" AND n.notebook_id = %s::bigint{beyond} {order}) n {author} WHERE {match} {order}",
            (book.id, *after, recent, *likes, limit),
        )
        if len(found) < limit:
            within = f"n.is_large AND n.notebook_id = %s::bigint{beyond} AND {match}"
            if any(len(w) > 2 for w in words):
                source = f"(SELECT * FROM notes n WHERE {within} OFFSET 0) n {author}"
            else:  # aucun trigramme à chercher : parcours ordonné
                source = f"notes n {author} WHERE {within}"
            found = fetch(
                f"SELECT {columns} FROM {source} {order}", (book.id, *after, *likes, limit), False
            )
        rows = [*rows, *found]
    rows = sorted(rows, key=lambda n: (n.updated_at, n.id), reverse=True)[:limit]
    return _page(rows, limit - 1, lambda n: ("s", n.updated_at, n.id))


# Versions : la courante est dans `notes`, les autres dans `note_versions`.

VERSIONS = """SELECT v.version, v.title, v.body, v.created_at, a.email, a.name FROM (
  SELECT n.version, n.title, n.body, n.updated_at AS created_at, n.version_author_id AS author_id
  FROM notes n WHERE n.id = %s::bigint
  UNION ALL
  SELECT o.version, o.title, o.body, o.created_at, o.author_id
  FROM note_versions o WHERE o.note_id = %s::bigint
) v JOIN users a ON a.id = v.author_id"""


def versions(note_id, limit, after):
    before = after[0] if after else 2**31 - 1
    rows = fetch(
        f"{VERSIONS} WHERE v.version < %s::int ORDER BY v.version DESC LIMIT %s::int",
        (note_id, note_id, before, limit + 1),
    )
    return _page(rows, limit, lambda v: ("v", v.version))


def version(note_id, number):
    row = number < 2**31 and first(f"{VERSIONS} WHERE v.version = %s::int", (note_id, note_id, number))
    if not row:
        raise NotFound
    return row


def attachments(note_id):
    return fetch(
        "SELECT id, name, size FROM attachments WHERE note_id = %s::bigint ORDER BY id", (note_id,)
    )
