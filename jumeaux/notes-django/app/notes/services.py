"""Écritures, partagées par les pages et l'API. Ordre des verrous : carnet, puis note."""

from django.db import IntegrityError, transaction

from . import queries
from .models import Attachment, Member, Note, Notebook, NoteVersion, User
from .rules import (
    MAX_ATTACHMENT_BYTES, MAX_ATTACHMENTS, MAX_KEYWORDS, Conflict, Forbidden, Invalid, NotFound,
    clean_file_name, now,
)

LARGE_NOTEBOOK = 2000  # au-delà, les notes d'un carnet entrent dans les index de recherche
RANK = {"reader": 0, "editor": 1, "owner": 2}


def require(row, role):
    if RANK[row.role] < RANK[role]:
        raise Forbidden


def _notebook(user, notebook_id, role):
    book = queries.notebook(user.id, notebook_id)
    require(book, role)
    return book


def _note(user, note_id):
    note = queries.note(user.id, note_id)
    require(note, "editor")
    return note


def _lock(model, pk):
    row = model.objects.select_for_update(no_key=True).filter(pk=pk).first()
    if row is None:
        raise NotFound
    return row


# Carnets


@transaction.atomic
def create_notebook(user, name):
    book = Notebook.objects.create(name=name, created_at=now())
    Member.objects.create(notebook=book, user_id=user.id, role="owner")
    return book.id


def rename_notebook(user, notebook_id, name):
    _notebook(user, notebook_id, "owner")
    Notebook.objects.filter(id=notebook_id).update(name=name)


def delete_notebook(user, notebook_id):
    _notebook(user, notebook_id, "owner")
    Notebook.objects.filter(id=notebook_id).delete()


# Membres


def invite(user, notebook_id, email, role):
    _notebook(user, notebook_id, "owner")
    guest = User.objects.filter(email=email).values_list("id", flat=True).first()
    if guest is None:
        raise Invalid("Aucun compte n'a cette adresse.")
    try:
        with transaction.atomic():
            Member.objects.create(notebook_id=notebook_id, user_id=guest, role=role)
    except IntegrityError:
        if not Notebook.objects.filter(id=notebook_id).exists():
            raise NotFound from None
        raise Invalid("Ce compte est déjà membre du carnet.") from None
    return guest


def _others(notebook_id, user_id):
    """Un membre sur lequel l'owner peut agir : tous sauf l'owner."""
    role = Member.objects.filter(notebook_id=notebook_id, user_id=user_id).values_list("role", flat=True).first()
    if role is None:
        raise NotFound
    if role == "owner":
        raise Invalid("Cette action ne s'applique pas au propriétaire.")
    return Member.objects.filter(notebook_id=notebook_id, user_id=user_id).exclude(role="owner")


def change_role(user, notebook_id, user_id, role):
    _notebook(user, notebook_id, "owner")
    _others(notebook_id, user_id).update(role=role)


def remove_member(user, notebook_id, user_id):
    _notebook(user, notebook_id, "reader" if user_id == user.id else "owner")
    _others(notebook_id, user_id).delete()


def transfer(user, notebook_id, user_id):
    _notebook(user, notebook_id, "owner")
    if user_id == user.id:
        raise Invalid("Ce compte est déjà propriétaire du carnet.")
    with transaction.atomic():
        _lock(Notebook, notebook_id)
        members = Member.objects.filter(notebook_id=notebook_id)
        if not members.filter(user_id=user.id, role="owner").update(role="editor"):
            raise Forbidden
        if not members.filter(user_id=user_id).update(role="owner"):
            raise Invalid("Ce compte n'est pas membre du carnet.")


# Notes


def _count_keywords(book, removed, added):
    for word in removed:
        book.keyword_counts[word] -= 1
        if not book.keyword_counts[word]:
            del book.keyword_counts[word]
    for word in added:
        book.keyword_counts[word] = book.keyword_counts.get(word, 0) + 1


def create_note(user, notebook_id, title, body, pinned=False, remind_on=None, keywords=()):
    _notebook(user, notebook_id, "editor")
    instant = now()
    with transaction.atomic():
        book = _lock(Notebook, notebook_id)
        book.note_count += 1
        changed = ["note_count"]
        if keywords:
            _count_keywords(book, (), keywords)
            changed.append("keyword_counts")
        if book.note_count >= LARGE_NOTEBOOK and not book.is_large:
            book.is_large = True
            changed.append("is_large")
            Note.objects.filter(notebook_id=notebook_id).update(is_large=True)
        book.save(update_fields=changed)
        return Note.objects.create(
            notebook_id=notebook_id, author_id=user.id, version_author_id=user.id,
            title=title, body=body, pinned=pinned, remind_on=remind_on, keywords=list(keywords),
            created_at=instant, updated_at=instant, is_large=book.is_large,
        ).id


def _new_version(user, note, title, body):
    if (title, body) == (note.title, note.body):
        return
    NoteVersion.objects.create(
        note_id=note.id, version=note.version, author_id=note.version_author_id,
        title=note.title, body=note.body, created_at=note.updated_at,
    )
    note.title, note.body, note.version = title, body, note.version + 1
    note.version_author_id = user.id
    note.updated_at = max(now(), note.updated_at)
    note.save(update_fields=["title", "body", "version", "version_author_id", "updated_at"])


# Une seule instruction, donc atomique : la note change si la version portée est encore la courante
# et si le texte diffère ; la version dépassée est archivée. De N modifications simultanées, la
# première verrouille la ligne, les autres relisent `version` et ne trouvent rien.
EDIT = """
WITH changed AS (
  UPDATE notes SET title = %s, body = %s, version = version + 1, version_author_id = %s::bigint,
    updated_at = greatest(updated_at, %s)
  WHERE id = %s::bigint AND version = %s::int AND (title, body) IS DISTINCT FROM (%s::text, %s::text)
  RETURNING old.*
)
INSERT INTO note_versions (note_id, version, author_id, title, body, created_at)
SELECT id, version, version_author_id, title, body, updated_at FROM changed
RETURNING version"""


def edit_note(user, note_id, title, body, version):
    _note(user, note_id)
    if version is not None and 0 < version < 2**31 and queries.fetch(EDIT, (
        title, body, user.id, now(), note_id, version, title, body
    )):
        return
    if queries.note(user.id, note_id).version != version:
        raise Conflict("La note a été modifiée entre-temps : votre modification n'est pas enregistrée.")


def restore(user, note_id, number):
    _note(user, note_id)
    old = queries.version(note_id, number)
    with transaction.atomic():
        _new_version(user, _lock(Note, note_id), old.title, old.body)


def update_note(user, note_id, keywords=None, **fields):
    """Épingle, rappel, mots-clés. `keywords` : fonction de l'ancienne liste vers la nouvelle."""
    seen = _note(user, note_id)
    if keywords is None:
        Note.objects.filter(id=note_id).update(**fields)
        return
    with transaction.atomic():
        book = _lock(Notebook, seen.notebook_id)
        note = _lock(Note, note_id)
        words = keywords(note.keywords)
        if len(words) > MAX_KEYWORDS:
            raise Invalid(f"Une note porte au plus {MAX_KEYWORDS} mots-clés.")
        if words != note.keywords:
            _count_keywords(book, set(note.keywords) - set(words), set(words) - set(note.keywords))
            book.save(update_fields=["keyword_counts"])
            fields["keywords"] = words
        if fields:
            Note.objects.filter(id=note_id).update(**fields)


def delete_note(user, note_id):
    seen = _note(user, note_id)
    with transaction.atomic():
        book = _lock(Notebook, seen.notebook_id)
        note = _lock(Note, note_id)
        book.note_count -= 1
        changed = ["note_count"]
        if note.keywords:
            _count_keywords(book, note.keywords, ())
            changed.append("keyword_counts")
        book.save(update_fields=changed)
        Note.objects.filter(id=note_id).delete()
    return seen.notebook_id


# Pièces jointes


def attach(user, note_id, upload, name):
    _note(user, note_id)
    if upload is None:
        raise Invalid("Choisissez un fichier.")
    name = clean_file_name(name)
    if not 1 <= upload.size <= MAX_ATTACHMENT_BYTES:
        raise Invalid("Pièce jointe : de 1 octet à 2 Mio.")
    with transaction.atomic():
        note = _lock(Note, note_id)
        if note.attachment_count >= MAX_ATTACHMENTS:
            raise Invalid(f"Une note a au plus {MAX_ATTACHMENTS} pièces jointes.")
        Attachment.objects.create(note_id=note_id, name=name, size=upload.size, data=upload.read())
        Note.objects.filter(id=note_id).update(attachment_count=note.attachment_count + 1)


def detach(user, note_id, attachment_id):
    _note(user, note_id)
    with transaction.atomic():
        note = _lock(Note, note_id)
        gone, _ = Attachment.objects.filter(id=attachment_id, note_id=note_id).delete()
        if not gone:
            raise NotFound
        Note.objects.filter(id=note_id).update(attachment_count=note.attachment_count - 1)
