"""Schéma. Les suppressions en cascade sont faites par PostgreSQL (DB_CASCADE).

La version courante d'une note vit dans `notes` ; `note_versions` ne garde que les
versions dépassées. Compteurs (`note_count`, `keyword_counts`, `attachment_count`) :
tenus dans la transaction de l'écriture, sous le verrou de la ligne du carnet ou de la note.
"""

from django.contrib.postgres.fields import ArrayField
from django.contrib.postgres.indexes import GinIndex
from django.db import models
from django.db.models import Q


class User(models.Model):
    email = models.TextField(unique=True)
    password = models.TextField()
    name = models.TextField()

    class Meta:
        db_table = "users"


class Session(models.Model):
    key = models.BinaryField(primary_key=True)  # SHA-256 du cookie
    user = models.ForeignKey(User, models.DB_CASCADE)
    expires_at = models.DateTimeField()

    class Meta:
        db_table = "sessions"


class ApiToken(models.Model):
    key = models.BinaryField(primary_key=True)  # SHA-256 du jeton
    user = models.ForeignKey(User, models.DB_CASCADE)
    created_at = models.DateTimeField()

    class Meta:
        db_table = "api_tokens"


class Notebook(models.Model):
    name = models.TextField()
    created_at = models.DateTimeField()
    note_count = models.IntegerField(default=0)
    keyword_counts = models.JSONField(default=dict)  # {mot: nombre de notes}
    is_large = models.BooleanField(default=False)  # ses notes sont dans les index de recherche

    class Meta:
        db_table = "notebooks"


class Member(models.Model):
    pk = models.CompositePrimaryKey("notebook_id", "user_id")
    notebook = models.ForeignKey(Notebook, models.DB_CASCADE, db_index=False)
    user = models.ForeignKey(User, models.DB_CASCADE)
    role = models.TextField()

    class Meta:
        db_table = "members"
        constraints = [
            models.UniqueConstraint("notebook", condition=Q(role="owner"), name="one_owner"),
            models.CheckConstraint(
                condition=Q(role__in=["owner", "editor", "reader"]), name="role_valid"
            ),
        ]


class Note(models.Model):
    notebook = models.ForeignKey(Notebook, models.DB_CASCADE, db_index=False)
    author = models.ForeignKey(User, models.DO_NOTHING, db_index=False, related_name="+")
    title = models.TextField()
    body = models.TextField()
    version = models.IntegerField(default=1)
    version_author = models.ForeignKey(User, models.DO_NOTHING, db_index=False, related_name="+")
    created_at = models.DateTimeField()
    updated_at = models.DateTimeField()
    pinned = models.BooleanField(default=False)
    remind_on = models.DateField(null=True)
    keywords = ArrayField(models.TextField(), default=list)  # triés
    attachment_count = models.SmallIntegerField(default=0)
    is_large = models.BooleanField(default=False)  # copie de notebook.is_large

    class Meta:
        db_table = "notes"
        indexes = [
            models.Index(fields=["notebook", "-pinned", "-updated_at", "-id"], name="notes_listing"),
            models.Index(
                fields=["notebook", "remind_on", "id"],
                condition=Q(remind_on__isnull=False), name="notes_reminders",
            ),
            models.Index(
                fields=["notebook", "-updated_at", "-id"],
                condition=Q(is_large=True), name="notes_recent",
            ),
            GinIndex(
                fields=["notebook", "keywords"], condition=Q(is_large=True),
                name="notes_keywords", fastupdate=False,
            ),
            # L'index de trigrammes de la recherche est créé en SQL (migration 0002).
        ]


class NoteVersion(models.Model):
    pk = models.CompositePrimaryKey("note_id", "version")
    note = models.ForeignKey(Note, models.DB_CASCADE, db_index=False)
    version = models.IntegerField()
    author = models.ForeignKey(User, models.DO_NOTHING, db_index=False, related_name="+")
    title = models.TextField()
    body = models.TextField()
    created_at = models.DateTimeField()

    class Meta:
        db_table = "note_versions"


class Attachment(models.Model):
    note = models.ForeignKey(Note, models.DB_CASCADE)
    name = models.TextField()
    size = models.IntegerField()
    data = models.BinaryField()

    class Meta:
        db_table = "attachments"
