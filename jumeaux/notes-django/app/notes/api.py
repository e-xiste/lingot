"""API JSON (annexe B), authentifiée par jeton : sans cookie, donc sans jeton CSRF."""

import re

import orjson
from django.core.exceptions import RequestDataTooBig
from django.http import HttpResponse, UnreadablePostError
from django.views.decorators.csrf import csrf_exempt

from . import auth, queries, services
from .render import instant
from .rules import (
    MAX_ID, Conflict, Forbidden, Invalid, NotFound, clean, clean_date, clean_email,
    clean_keywords, clean_role, clean_term, decode_cursor, lower,
)


def reply(data, status=200):
    return HttpResponse(orjson.dumps(data), status=status, content_type="application/json")


def error(status, code):
    return reply({"error": {"code": code}}, status)


def endpoint(**methods):
    """Une adresse de l'API : `endpoint(GET=lire, POST=creer)`."""

    @csrf_exempt
    def view(request, **kwargs):
        scheme, _, token = request.META.get("HTTP_AUTHORIZATION", "").partition(" ")
        user = None
        if scheme.lower() == "bearer" and token:
            user = queries.user_of_token(auth.digest(token.strip()))
        if user is None:
            response = error(401, "unauthorized")
            response["WWW-Authenticate"] = "Bearer"
            return response
        request.user = user
        method = methods.get(request.method)
        if method is None:
            response = error(405, "method_not_allowed")
            response["Allow"] = ", ".join(methods)
            return response
        try:
            data = method(request, **kwargs)
        except NotFound:
            return error(404, "not_found")
        except Forbidden:
            return error(403, "forbidden")
        except Conflict:
            return error(409, "conflict")
        except (Invalid, RequestDataTooBig, UnreadablePostError):
            return error(400, "invalid")
        if data is None:
            return HttpResponse(status=204)
        return reply(data, 201 if method in CREATES else 200)

    return view


# Lecture de la requête


def body(request):
    try:
        data = orjson.loads(request.body)
    except orjson.JSONDecodeError:
        raise Invalid from None
    if not isinstance(data, dict):
        raise Invalid
    return data


def whole(value):
    if type(value) is not int:
        raise Invalid
    return value


def boolean(value):
    if type(value) is not bool:
        raise Invalid
    return value


def limit_of(request):
    text = request.GET.get("limit", "20")
    if not re.fullmatch(r"[0-9]{1,4}", text) or not 1 <= int(text) <= 100:
        raise Invalid
    return int(text)


def pinned_of(request):
    value = request.GET.get("pinned", "false")
    if value not in ("true", "false"):
        raise Invalid
    return value == "true"


# Écriture de la réponse


def notebook_json(b):
    return {
        "id": b.id, "name": b.name, "role": b.role, "note_count": b.note_count,
        "created_at": instant(b.created_at),
    }


def member_json(m):
    return {"user_id": m.user_id, "email": m.email, "name": m.name, "role": m.role}


def note_json(n):
    return {
        "id": n.id, "notebook_id": n.notebook_id, "title": n.title, "body": n.body,
        "author": {"email": n.email, "name": n.name}, "version": n.version,
        "created_at": instant(n.created_at), "updated_at": instant(n.updated_at),
        "pinned": n.pinned, "remind_on": n.remind_on, "keywords": n.keywords,
        "attachment_count": n.attachment_count,
    }


def version_json(v):
    return {
        "version": v.version, "title": v.title, "body": v.body,
        "author": {"email": v.email, "name": v.name}, "created_at": instant(v.created_at),
    }


def rows(items, write, cursor=None):
    return {"rows": [write(i) for i in items], "next_cursor": cursor}


# Compte et carnets


def me(request):
    return {"email": request.user.email, "name": request.user.name}


def notebook(request, id):
    return notebook_json(queries.notebook(request.user.id, id))


def notebook_list(request):
    return rows(queries.notebooks(request.user.id), notebook_json)


def notebook_name(request):
    return clean(body(request).get("name"), 1, 80, "name")


def notebook_create(request):
    return notebook(request, services.create_notebook(request.user, notebook_name(request)))


def allowed(request, id, role):
    """Le rôle passe avant la forme du corps."""
    services.require(queries.notebook(request.user.id, id), role)


def notebook_rename(request, id):
    allowed(request, id, "owner")
    services.rename_notebook(request.user, id, notebook_name(request))
    return notebook(request, id)


def notebook_delete(request, id):
    services.delete_notebook(request.user, id)


def notebook_owner(request, id):
    allowed(request, id, "owner")
    user_id = whole(body(request).get("user_id"))
    if not 0 < user_id <= MAX_ID:
        raise Invalid
    services.transfer(request.user, id, user_id)
    return notebook(request, id)


# Membres


def one_member(id, user_id):
    found = queries.members(id, user_id)
    if not found:
        raise NotFound
    return member_json(found[0])


def member_list(request, id):
    allowed(request, id, "reader")
    return rows(queries.members(id), member_json)


def member_invite(request, id):
    allowed(request, id, "owner")
    data = body(request)
    guest = services.invite(request.user, id, clean_email(data.get("email")), clean_role(data.get("role")))
    return one_member(id, guest)


def member_change(request, id, user_id):
    allowed(request, id, "owner")
    services.change_role(request.user, id, user_id, clean_role(body(request).get("role")))
    return one_member(id, user_id)


def member_remove(request, id, user_id):
    services.remove_member(request.user, id, user_id)


# Notes


def note(request, id):
    return note_json(queries.note(request.user.id, id))


def note_list(request, id):
    book = queries.notebook(request.user.id, id)
    keyword = request.GET.get("keyword")
    if keyword is not None:
        keyword = lower(clean(keyword, 1, 1000, "keyword"))
    after = decode_cursor("n", request.GET.get("cursor"))
    found, cursor = queries.notes_of(
        book, services.keyword_counts(book), pinned_of(request), keyword, limit_of(request), after
    )
    return rows(found, note_json, cursor)


def labels(data):
    """Les champs facultatifs présents : épingle, rappel, mots-clés."""
    fields = {}
    if "pinned" in data:
        fields["pinned"] = boolean(data["pinned"])
    if "remind_on" in data:
        fields["remind_on"] = None if data["remind_on"] is None else clean_date(data["remind_on"])
    if "keywords" in data:
        fields["keywords"] = clean_keywords(data["keywords"])
    return fields


def texts(data):
    return clean(data.get("title"), 1, 120, "title"), clean(data.get("body"), 0, 20000, "body")


def note_create(request, id):
    allowed(request, id, "editor")
    data = body(request)
    return note(request, services.create_note(request.user, id, *texts(data), **labels(data)))


def note_edit(request, id):
    services.require(queries.note(request.user.id, id), "editor")
    data = body(request)
    services.edit_note(request.user, id, *texts(data), whole(data.get("version")))
    return note(request, id)


def note_label(request, id):
    services.require(queries.note(request.user.id, id), "editor")
    fields = labels(body(request))
    if not fields:
        raise Invalid
    if "keywords" in fields:
        words = fields.pop("keywords")
        services.update_note(request.user, id, keywords=lambda old: words, **fields)
    else:
        services.update_note(request.user, id, **fields)
    return note(request, id)


def note_delete(request, id):
    services.delete_note(request.user, id)


def version_list(request, id):
    queries.note(request.user.id, id)
    found, cursor = queries.versions(id, limit_of(request), decode_cursor("v", request.GET.get("cursor")))
    return rows(found, version_json, cursor)


def version_restore(request, id, number):
    services.restore(request.user, id, number)
    return note(request, id)


def search(request):
    words = clean_term(request.GET.get("q"))
    after = decode_cursor("s", request.GET.get("cursor"))
    found, cursor = queries.search(request.user.id, words, limit_of(request), after)
    return rows(found, note_json, cursor)


def reminders(request):
    after = decode_cursor("r", request.GET.get("cursor"))
    found, cursor = queries.reminders(request.user.id, limit_of(request), after)
    return rows(found, note_json, cursor)


CREATES = {notebook_create, member_invite, note_create}
