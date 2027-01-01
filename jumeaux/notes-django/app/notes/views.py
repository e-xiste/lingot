from functools import wraps
from urllib.parse import urlencode

from django.http import HttpResponse, HttpResponseRedirect
from django.utils.http import content_disposition_header

from . import auth, queries, services
from .api import error as api_error
from .models import Attachment
from .render import keyword_filters, page
from .rules import (
    Conflict, Forbidden, Invalid, NotFound, clean, clean_date, clean_email, clean_keyword,
    clean_role, clean_term, decode_cursor, lower, today,
)

PAGE = 20
REMINDER_PAGE = 50


# Erreurs


def _error(request, status, message):
    if request.path.startswith("/api/"):
        code = {400: "invalid", 403: "forbidden", 404: "not_found"}.get(status, "error")
        return api_error(status, code)
    if request.user is None and status != 500:
        auth.load_user(request)
    return page(request, "error.html", status, message)


def not_found(request, exception=None):
    return _error(request, 404, "Cette page n'existe pas.")


def bad_request(request, exception=None):
    return _error(request, 400, "Requête invalide.")


def server_error(request):
    return _error(request, 500, "Erreur interne. Réessayez.")


def csrf_failure(request, reason=""):
    return _error(request, 403, "Formulaire expiré ou envoyé depuis un autre site.")


def too_large(request):
    return _error(request, 413, "Envoi trop volumineux.")


def handle(view):
    """Page protégée : session exigée, erreurs du domaine rendues en 404, 403 ou 400."""

    @auth.signed_in
    @wraps(view)
    def wrapper(request, *args, **kwargs):
        try:
            return view(request, *args, **kwargs)
        except NotFound:
            return not_found(request)
        except Forbidden:
            return _error(request, 403, "Votre rôle ne permet pas cette action.")
        except Invalid as problem:
            return _error(request, 400, str(problem))

    return wrapper


def action(parent):
    """Formulaire à sa propre adresse : redirige en cas de succès, sinon réaffiche la page `parent`."""

    def decorate(view):
        @handle
        @wraps(view)
        def wrapper(request, id, **kwargs):
            if request.method != "POST":
                return HttpResponseRedirect(parent.path.format(id))
            try:
                return HttpResponseRedirect(view(request, id, **kwargs) or parent.path.format(id))
            except (Invalid, Conflict) as problem:
                return parent(request, id, problem)

        return wrapper

    return decorate


def shown_at(path):
    def decorate(view):
        view.path = path
        return view

    return decorate


def refused(problem):
    return {"error": str(problem), "status": problem.status} if problem else {}


def next_link(request, cursor):
    if cursor is None:
        return None
    kept = {k: v for k, v in request.GET.items() if k != "cursor"}
    return "?" + urlencode({**kept, "cursor": cursor})


# Comptes


def signup(request):
    auth.load_user(request)
    if request.method != "POST":
        return page(request, "signup.html")
    form = request.POST
    try:
        user_id = auth.sign_up(
            clean_email(form.get("email")), form.get("password", ""), clean(form.get("name"), 1, 50, "Nom")
        )
    except Invalid as problem:
        return page(request, "signup.html", form=form, **refused(problem))
    return auth.open_session(request, user_id)


def login(request):
    auth.load_user(request)
    if request.method != "POST":
        return page(request, "login.html")
    form = request.POST
    try:
        try:
            email = clean_email(form.get("email"))
        except Invalid:
            raise Invalid("Adresse ou mot de passe incorrect.") from None
        user_id = auth.check_login(email, form.get("password", ""))
    except Invalid as problem:
        return page(request, "login.html", form=form, **refused(problem))
    return auth.open_session(request, user_id)


def logout(request):
    if request.method != "POST":
        return HttpResponseRedirect("/")
    return auth.close_session(request)


@handle
def settings(request):
    token = auth.create_token(request.user.id) if request.method == "POST" else None
    return page(request, "settings.html", fresh=token)


# Carnets


@handle
def home(request):
    problem = None
    if request.method == "POST":
        try:
            name = clean(request.POST.get("name"), 1, 80, "Nom du carnet")
            return HttpResponseRedirect(f"/notebooks/{services.create_notebook(request.user, name)}")
        except Invalid as refusal:
            problem = refusal
    return page(
        request, "home.html", books=queries.notebooks(request.user.id), draft=request.POST, **refused(problem)
    )


@shown_at("/notebooks/{}")
def show_notebook(request, id, problem=None):
    book = queries.notebook(request.user.id, id)
    pinned = request.GET.get("pinned") == "true"
    keyword = lower(request.GET.get("keyword", "")).strip() or None
    after = decode_cursor("n", request.GET.get("cursor"))
    notes, cursor = queries.notes_of(book, pinned, keyword, PAGE, after, queries.ROW)
    return page(
        request, "notebook.html", book=book, notes=notes, filters=keyword_filters(book.keyword_counts), pinned=pinned,
        keyword=keyword, next=next_link(request, cursor), draft=request.POST, **refused(problem),
    )


@handle
def notebook(request, id):
    if request.method != "POST":
        return show_notebook(request, id)
    try:
        note_id = services.create_note(
            request.user, id,
            clean(request.POST.get("title"), 1, 120, "Titre"),
            clean(request.POST.get("body", ""), 0, 20000, "Texte"),
        )
    except Invalid as problem:
        services.require(queries.notebook(request.user.id, id), "editor")
        return show_notebook(request, id, problem)
    return HttpResponseRedirect(f"/notes/{note_id}")


@action(show_notebook)
def notebook_rename(request, id):
    services.require(queries.notebook(request.user.id, id), "owner")
    services.rename_notebook(request.user, id, clean(request.POST.get("name"), 1, 80, "Nom du carnet"))


@action(show_notebook)
def notebook_delete(request, id):
    services.delete_notebook(request.user, id)
    return "/"


# Membres


@shown_at("/notebooks/{}/members")
def show_members(request, id, problem=None):
    book = queries.notebook(request.user.id, id)
    return page(
        request, "members.html", book=book, members=queries.members(id), draft=request.POST, **refused(problem)
    )


@handle
def members(request, id):
    if request.method != "POST":
        return show_members(request, id)
    services.require(queries.notebook(request.user.id, id), "owner")
    try:
        services.invite(
            request.user, id, clean_email(request.POST.get("email")), clean_role(request.POST.get("role"))
        )
    except Invalid as problem:
        return show_members(request, id, problem)
    return HttpResponseRedirect(f"/notebooks/{id}/members")


@action(show_members)
def member_role(request, id, user_id):
    services.require(queries.notebook(request.user.id, id), "owner")
    services.change_role(request.user, id, user_id, clean_role(request.POST.get("role")))


@action(show_members)
def member_remove(request, id, user_id):
    services.remove_member(request.user, id, user_id)


@action(show_members)
def member_transfer(request, id, user_id):
    services.transfer(request.user, id, user_id)


@action(show_members)
def leave(request, id):
    services.remove_member(request.user, id, request.user.id)
    return "/"


# Notes


@shown_at("/notes/{}")
def show_note(request, id, problem=None):
    note = queries.note(request.user.id, id)
    files = queries.attachments(id) if note.attachment_count else []
    draft = {}
    if problem and "body" in request.POST:
        draft = request.POST
    return page(
        request, "note.html", note=note, files=files, draft=draft, conflict=isinstance(problem, Conflict),
        **refused(problem),
    )


@handle
def note(request, id):
    if request.method != "POST":
        return show_note(request, id)
    form = request.POST
    services.require(queries.note(request.user.id, id), "editor")
    try:
        number = form.get("version", "")
        services.edit_note(
            request.user, id,
            clean(form.get("title"), 1, 120, "Titre"),
            clean(form.get("body"), 0, 20000, "Texte"),
            int(number) if number.isdecimal() and len(number) < 10 else None,
        )
    except (Invalid, Conflict) as problem:
        return show_note(request, id, problem)
    return HttpResponseRedirect(f"/notes/{id}")


@action(show_note)
def note_pin(request, id):
    services.update_note(request.user, id, pinned=True)


@action(show_note)
def note_unpin(request, id):
    services.update_note(request.user, id, pinned=False)


@action(show_note)
def note_remind(request, id):
    services.require(queries.note(request.user.id, id), "editor")
    text = clean(request.POST.get("remind_on"), 0, 20, "Date de rappel")
    services.update_note(request.user, id, remind_on=clean_date(text) if text else None)


@action(show_note)
def note_keyword_add(request, id):
    services.require(queries.note(request.user.id, id), "editor")
    word = clean_keyword(request.POST.get("keyword"))
    services.update_note(request.user, id, keywords=lambda old: sorted({*old, word}))


@action(show_note)
def note_keyword_remove(request, id):
    word = request.POST.get("keyword")
    services.update_note(request.user, id, keywords=lambda old: [w for w in old if w != word])


@action(show_note)
def note_delete(request, id):
    return f"/notebooks/{services.delete_note(request.user, id)}"


@handle
def history(request, id):
    note = queries.note(request.user.id, id)
    rows, cursor = queries.versions(id, PAGE, decode_cursor("v", request.GET.get("cursor")))
    return page(request, "history.html", note=note, versions=rows, next=next_link(request, cursor))


@handle
def version(request, id, number):
    note = queries.note(request.user.id, id)
    return page(request, "version.html", note=note, version=queries.version(id, number))


@action(show_note)
def version_restore(request, id, number):
    services.restore(request.user, id, number)


# Pièces jointes


@action(show_note)
def attachment_add(request, id):
    services.attach(request.user, id, request.FILES.get("file"), request.upload_name)


@action(show_note)
def attachment_remove(request, id, attachment_id):
    services.detach(request.user, id, attachment_id)


@handle
def attachment(request, id, attachment_id):
    queries.note(request.user.id, id)
    file = Attachment.objects.filter(id=attachment_id, note_id=id).first()
    if file is None:
        raise NotFound
    response = HttpResponse(bytes(file.data), content_type="application/octet-stream")
    response["Content-Disposition"] = content_disposition_header(True, file.name)
    response["Content-Encoding"] = "identity"  # pas de compression ; retiré par le middleware
    return response


# Recherche et rappels


@handle
def search(request):
    term, rows, cursor, problem = request.GET.get("q"), [], None, None
    if term is not None:
        try:
            words = clean_term(term)
            after = decode_cursor("s", request.GET.get("cursor"))
            rows, cursor = queries.search(request.user.id, words, PAGE, after, queries.ROW)
        except Invalid as refusal:
            problem = refusal
    return page(
        request, "search.html", term=term, notes=rows, next=next_link(request, cursor), **refused(problem)
    )


@handle
def reminders(request):
    after = decode_cursor("r", request.GET.get("cursor"))
    rows, cursor = queries.reminders(request.user.id, REMINDER_PAGE, after, queries.ROW)
    return page(request, "reminders.html", notes=rows, today=today(), next=next_link(request, cursor))
