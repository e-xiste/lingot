import json
from functools import wraps
from hashlib import sha256

from django.contrib.auth.decorators import login_not_required
from django.core.exceptions import ValidationError
from django.http import JsonResponse
from django.views.decorators.csrf import csrf_exempt

from . import queries
from .errors import api_error
from .models import ApiToken, Priority, Task
from .validation import clean_due, clean_priority, clean_title


def token_digest(token):
    return sha256(token.encode()).digest()


def endpoint(*methods):
    """Authentifie par jeton et passe l'identifiant de l'utilisateur à la vue."""

    def decorate(view):
        @csrf_exempt
        @login_not_required
        @wraps(view)
        def wrapped(request, **kwargs):
            scheme, _, token = request.headers.get("Authorization", "").partition(" ")
            user_id = None
            if scheme.lower() == "bearer":
                digest = token_digest(token.strip())
                user_id = ApiToken.objects.filter(digest=digest).values_list("user_id", flat=True).first()
            if user_id is None:
                response = api_error(401, "unauthorized")
                response["WWW-Authenticate"] = "Bearer"
                return response
            if request.method not in methods:
                response = api_error(405, "method_not_allowed")
                response["Allow"] = ", ".join(methods)
                return response
            return view(request, user_id, **kwargs)

        return wrapped

    return decorate


@endpoint("GET")
def lists(request, user_id):
    rows = [{"id": id, "name": name, "role": role} for id, name, role in queries.user_lists(user_id)]
    return JsonResponse({"rows": rows, "next_cursor": None})


@endpoint("GET", "POST")
def tasks(request, user_id, list_id):
    access = queries.list_access(user_id, list_id)
    if request.method == "POST":
        access.require_write()
        return _create_task(request, list_id)

    page, cursor = queries.task_page(list_id, queries.Filters.parse(request.GET))
    names = queries.tag_names({tag_id for task in page for tag_id in task.tag_ids})
    rows = [
        {
            "id": task.id,
            "title": task.title,
            "done": task.done,
            "due": task.due.isoformat() if task.due else None,
            "priority": task.priority,
            "tags": [{"id": tag_id, "name": names[tag_id]} for tag_id in task.tag_ids if tag_id in names],
        }
        for task in page
    ]
    return JsonResponse({"rows": rows, "next_cursor": cursor and queries.format_cursor(cursor)})


def _create_task(request, list_id):
    try:
        body = json.loads(request.body)
    except (ValueError, RecursionError):
        return api_error(400, "invalid_json")
    if not isinstance(body, dict):
        return api_error(400, "invalid_json")
    due = body.get("due")
    if due == "":  # vide n'est ni une date ni null
        return api_error(400, "invalid_due")
    try:
        task = Task(
            list_id=list_id,
            title=clean_title(body.get("title")),
            due=clean_due(due),
            priority=clean_priority(body.get("priority", Priority.NORMAL)),
        )
    except ValidationError as error:
        return api_error(400, error.code)
    task.save(force_insert=True)
    return JsonResponse({"id": task.id}, status=201)
