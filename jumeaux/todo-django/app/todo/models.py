from django.contrib.auth.base_user import AbstractBaseUser, BaseUserManager
from django.db import models
from django.db.models.functions import Now, Upper

# Rang d'une tâche sans échéance : après toutes les dates.
NO_DUE = 2_147_483_647


class DaysSinceEpoch(models.Func):
    """date -> nombre de jours depuis 1970-01-01, ou NO_DUE sans échéance."""

    template = f"COALESCE(%(expressions)s - DATE '1970-01-01', {NO_DUE})"
    output_field = models.IntegerField()


class UserManager(BaseUserManager):
    def get_by_natural_key(self, email):
        return self.get(email__iexact=email)


class User(AbstractBaseUser):
    email = models.CharField(max_length=254)
    last_login = None

    USERNAME_FIELD = "email"
    objects = UserManager()

    class Meta:
        db_table = "users"
        constraints = [models.UniqueConstraint(Upper("email"), name="users_email_uniq")]


class List(models.Model):
    # Ordre alphabétique humain (« Épicerie » avant « Travaux »), pas celui des octets.
    name = models.TextField(db_collation="fr-x-icu")
    created_at = models.DateTimeField(db_default=Now())

    class Meta:
        db_table = "lists"


class Role(models.TextChoices):
    OWNER = "owner"
    WRITE = "write"
    READ = "read"


class Member(models.Model):
    list = models.ForeignKey(List, models.DB_CASCADE, db_index=False)
    user = models.ForeignKey(User, models.DB_CASCADE)
    role = models.CharField(max_length=5, choices=Role)

    class Meta:
        db_table = "members"
        constraints = [
            models.UniqueConstraint("list", "user", name="members_list_user_uniq"),
            models.UniqueConstraint("list", condition=models.Q(role="owner"), name="members_owner_uniq"),
            models.CheckConstraint(condition=models.Q(role__in=Role.values), name="members_role_ck"),
        ]


class Priority(models.TextChoices):
    LOW = "low"
    NORMAL = "normal"
    HIGH = "high"


class Task(models.Model):
    list = models.ForeignKey(List, models.DB_CASCADE, db_index=False)
    title = models.CharField(max_length=200)
    done = models.BooleanField(default=False, db_default=False)
    due = models.DateField(null=True)
    priority = models.CharField(
        max_length=6, choices=Priority, default=Priority.NORMAL, db_default=Priority.NORMAL
    )
    created_at = models.DateTimeField(db_default=Now())
    # Clé de tri sans NULL : la pagination par curseur compare (due_rank, id) et
    # descend directement dans l'index.
    due_rank = models.GeneratedField(
        expression=DaysSinceEpoch("due"), output_field=models.IntegerField(), db_persist=True
    )

    class Meta:
        db_table = "tasks"
        indexes = [
            models.Index("list", "due_rank", "id", name="tasks_list_due_idx"),
            # Sert les filtres, « Aujourd'hui » et les comptes (index seul).
            models.Index("list", "done", "due_rank", "id", name="tasks_list_done_due_idx"),
        ]
        constraints = [
            models.CheckConstraint(condition=models.Q(priority__in=Priority.values), name="tasks_priority_ck"),
        ]


class Tag(models.Model):
    list = models.ForeignKey(List, models.DB_CASCADE, db_index=False)
    name = models.CharField(max_length=50)

    class Meta:
        db_table = "tags"
        constraints = [models.UniqueConstraint("list", "name", name="tags_list_name_uniq")]


class TaskTag(models.Model):
    task = models.ForeignKey(Task, models.DB_CASCADE, db_index=False)
    tag = models.ForeignKey(Tag, models.DB_CASCADE, db_index=False)

    class Meta:
        db_table = "task_tags"
        constraints = [models.UniqueConstraint("task", "tag", name="task_tags_uniq")]
        indexes = [models.Index("tag", "task", name="task_tags_tag_idx")]


class ApiToken(models.Model):
    """Seule l'empreinte du jeton est gardée : le jeton n'est montré qu'une fois."""

    digest = models.BinaryField(max_length=32, primary_key=True)
    user = models.ForeignKey(User, models.DB_CASCADE)
    created_at = models.DateTimeField(db_default=Now())

    class Meta:
        db_table = "api_tokens"
