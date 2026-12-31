from functools import wraps
from secrets import token_urlsafe
from urllib.parse import parse_qs, urlsplit

from django.contrib import auth
from django.contrib.auth.decorators import login_not_required
from django.core.exceptions import BadRequest, ValidationError
from django.db import IntegrityError, transaction
from django.http import HttpResponseNotAllowed, HttpResponseRedirect

from . import queries
from .api import token_digest
from .jinja import render_page
from .models import ApiToken, List, Member, Role, Tag, Task, TaskTag, User
from .queries import Filters, list_access, task_access
from .validation import (
    TAGS_PER_TASK,
    clean_due,
    clean_email,
    clean_list_name,
    clean_new_password,
    clean_priority,
    clean_tag_name,
    clean_title,
)

INVALID = 422  # formulaire compris mais refusé : la page est réaffichée avec l'erreur


def methods(*allowed):
    def decorate(view):
        @wraps(view)
        def wrapped(request, **kwargs):
            if request.method not in allowed and not (request.method == "HEAD" and "GET" in allowed):
                return HttpResponseNotAllowed(allowed)
            return view(request, **kwargs)

        return wrapped

    return decorate


def action(view):
    """Une adresse d'écriture. La recharger après une erreur ramène à la page."""

    @wraps(view)
    def wrapped(request, **kwargs):
        if request.method == "POST":
            return view(request, **kwargs)
        if request.method not in ("GET", "HEAD"):
            return HttpResponseNotAllowed(["POST"])
        if "task_id" in kwargs:
            return redirect(f"/tasks/{kwargs['task_id']}")
        return redirect(f"/lists/{kwargs['list_id']}" if "list_id" in kwargs else "/")

    return wrapped


redirect = HttpResponseRedirect


# --- Comptes ---------------------------------------------------------------


@login_not_required
@methods("GET", "POST")
def signup(request):
    if request.method == "GET" or request.method == "HEAD":
        return render_page(request, "signup.html")
    email = request.POST.get("email", "")
    try:
        user = User(email=clean_email(email))
        user.set_password(clean_new_password(request.POST.get("password", "")))
        try:
            user.save(force_insert=True)
        except IntegrityError:
            raise ValidationError("Un compte existe déjà avec cette adresse.") from None
    except ValidationError as error:
        return render_page(request, "signup.html", {"error": error.message, "email": email}, INVALID)
    auth.login(request, user, "django.contrib.auth.backends.ModelBackend")
    return redirect("/")


@login_not_required
@methods("GET", "POST")
def login(request):
    if request.method == "GET" or request.method == "HEAD":
        return render_page(request, "login.html")
    email = request.POST.get("email", "").strip()
    user = None
    if "\0" not in email:
        user = auth.authenticate(request, username=email, password=request.POST.get("password", ""))
    if user is None:
        context = {"error": "Adresse ou mot de passe incorrect.", "email": email}
        return render_page(request, "login.html", context, INVALID)
    auth.login(request, user)
    return redirect("/")


@login_not_required
@action
def logout(request):
    auth.logout(request)
    return redirect("/login")


@methods("GET", "POST")
def settings(request):
    token = None
    if request.method == "POST":
        token = token_urlsafe(32)
        ApiToken.objects.create(digest=token_digest(token), user_id=request.user.pk)
    return render_page(request, "settings.html", {"token": token})


# --- Tableau de bord et Aujourd'hui ----------------------------------------


@methods("GET")
def dashboard(request):
    return _dashboard(request)


def _dashboard(request, status=200, **context):
    context["lists"] = queries.dashboard(request.user.pk)
    return render_page(request, "dashboard.html", context, status)


@methods("GET")
def today(request):
    context = {"tasks": queries.due_today(request.user.pk), "today": queries.today()}
    return render_page(request, "today.html", context)


# --- Listes ----------------------------------------------------------------


@action
def list_create(request):
    name = request.POST.get("name", "")
    try:
        cleaned = clean_list_name(name)
    except ValidationError as error:
        return _dashboard(request, INVALID, error=error.message, name=name)
    with transaction.atomic():
        new = List.objects.create(name=cleaned)
        Member.objects.create(list=new, user_id=request.user.pk, role=Role.OWNER)
    return redirect(f"/lists/{new.pk}")


@methods("GET")
def list_page(request, list_id):
    access = list_access(request.user.pk, list_id)
    return _list_page(request, access, Filters.parse(request.GET))


def _list_page(request, access, filters=Filters(), status=200, *, entered=None, **context):
    tasks, cursor = queries.task_page(access.list_id, filters)
    context |= {
        "entered": entered or {},
        "access": access,
        "filters": filters,
        "tasks": tasks,
        "tags": queries.list_tags(access.list_id),
        "next_query": cursor and filters.query(cursor=cursor),
        "today": queries.today(),
    }
    return render_page(request, "list.html", context, status)


@action
def list_rename(request, list_id):
    access = list_access(request.user.pk, list_id)
    access.require_owner()
    name = request.POST.get("name", "")
    try:
        List.objects.filter(pk=list_id).update(name=clean_list_name(name))
    except ValidationError as error:
        return _list_page(request, access, status=INVALID, rename_error=error.message, new_name=name)
    return redirect(f"/lists/{list_id}")


@action
def list_delete(request, list_id):
    list_access(request.user.pk, list_id).require_owner()
    List.objects.filter(pk=list_id).delete()
    return redirect("/")


# --- Partage ---------------------------------------------------------------


@methods("GET", "POST")
def share(request, list_id):
    access = list_access(request.user.pk, list_id)
    access.require_owner()
    if request.method != "POST":
        return _share_page(request, access)
    email, role = request.POST.get("email", "").strip(), request.POST.get("role", "")
    try:
        if role not in (Role.READ, Role.WRITE):
            raise ValidationError("Choisissez lecture ou écriture.")
        user = None if "\0" in email else User.objects.filter(email__iexact=email).first()
        if user is None:
            raise ValidationError("Aucun compte n’a cette adresse.")
        # Une seule instruction : deux invitations simultanées ne font qu'un membre.
        try:
            Member.objects.create(list_id=list_id, user=user, role=role)
        except IntegrityError as error:
            if error.__cause__.diag.constraint_name != "members_list_user_uniq":
                raise
            raise ValidationError("Cette personne est déjà membre de la liste.") from None
    except ValidationError as error:
        return _share_page(request, access, INVALID, error=error.message, email=email, role=role)
    return redirect(f"/lists/{list_id}/share")


def _share_page(request, access, status=200, **context):
    context |= {"access": access, "members": queries.list_members(access.list_id)}
    return render_page(request, "share.html", context, status)


@action
def share_revoke(request, list_id):
    list_access(request.user.pk, list_id).require_owner()
    user_id = request.POST.get("user_id", "")
    if not (user_id.isascii() and user_id.isdigit() and len(user_id) <= 18):
        raise BadRequest
    Member.objects.filter(list_id=list_id, user_id=int(user_id)).exclude(role=Role.OWNER).delete()
    return redirect(f"/lists/{list_id}/share")


# --- Tâches ----------------------------------------------------------------


def _clean_task(post):
    return {
        "title": clean_title(post.get("title")),
        "due": clean_due(post.get("due")),
        "priority": clean_priority(post.get("priority", "normal")),
    }


def _back_to_list(request, list_id):
    """La page de la liste d'où vient le formulaire, filtres et curseur gardés."""
    referer = urlsplit(request.headers.get("Referer", ""))
    query = ""
    if referer.path == f"/lists/{list_id}":
        try:
            query = Filters.parse({k: v[0] for k, v in parse_qs(referer.query).items()}).query()
        except BadRequest:
            pass
    return redirect(f"/lists/{list_id}{query}")


@action
def task_create(request, list_id):
    access = list_access(request.user.pk, list_id)
    access.require_write()
    try:
        task = Task(list_id=list_id, **_clean_task(request.POST))
    except ValidationError as error:
        return _list_page(request, access, status=INVALID, error=error.message, entered=request.POST)
    task.save(force_insert=True)
    return redirect(f"/lists/{list_id}")


@methods("GET", "POST")
def task_page(request, task_id):
    task, access = task_access(request.user.pk, task_id)
    if request.method != "POST":
        return _task_page(request, task, access)
    access.require_write()
    try:
        fields = _clean_task(request.POST)
    except ValidationError as error:
        return _task_page(request, task, access, INVALID, error=error.message, entered=request.POST)
    Task.objects.filter(pk=task_id).update(**fields)
    return redirect(f"/lists/{access.list_id}")


def _task_page(request, task, access, status=200, **context):
    context |= {"task": task, "access": access, "tags": queries.task_tags(task.pk)}
    return render_page(request, "task.html", context, status)


@action
def task_toggle(request, task_id):
    task, access = task_access(request.user.pk, task_id)
    access.require_write()
    # Le bouton envoie l'état voulu : un double clic ne rouvre pas la tâche.
    done = request.POST.get("done")
    if done not in ("true", "false"):
        raise BadRequest
    Task.objects.filter(pk=task_id).update(done=done == "true")
    return _back_to_list(request, task.list_id)


@action
def task_delete(request, task_id):
    task, access = task_access(request.user.pk, task_id)
    access.require_write()
    Task.objects.filter(pk=task_id).delete()
    return _back_to_list(request, task.list_id)


@action
def tag_add(request, task_id):
    task, access = task_access(request.user.pk, task_id)
    access.require_write()
    name = request.POST.get("name", "")
    try:
        _attach_tag(task, clean_tag_name(name))
    except ValidationError as error:
        return _task_page(request, task, access, INVALID, tag_error=error.message, tag_name=name)
    return redirect(f"/tasks/{task_id}")


@transaction.atomic
def _attach_tag(task, name):
    # Le verrou sur la tâche sérialise les ajouts : la limite tient sous concurrence.
    Task.objects.select_for_update(no_key=True).filter(pk=task.pk).values_list("pk").first()
    names = [tag_name for _, tag_name in queries.task_tags(task.pk)]
    if name in names:
        return
    if len(names) >= TAGS_PER_TASK:
        raise ValidationError(f"Une tâche porte {TAGS_PER_TASK} étiquettes au plus.")
    tag, _ = Tag.objects.get_or_create(list_id=task.list_id, name=name)
    TaskTag.objects.create(task_id=task.pk, tag=tag)


@action
def tag_remove(request, task_id, tag_id):
    _, access = task_access(request.user.pk, task_id)
    access.require_write()
    TaskTag.objects.filter(task_id=task_id, tag_id=tag_id).delete()
    return redirect(f"/tasks/{task_id}")
