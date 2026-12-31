"""Vide la base et charge les six fichiers CSV de l'annexe C."""

import csv
import io
import os
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import psycopg
from django.contrib.auth.hashers import make_password
from django.core.management.base import BaseCommand, CommandError
from django.db import connection, transaction
from psycopg import sql

# fichier, table, colonnes ; dans l'ordre des dépendances.
FILES = [
    ("auth_user.csv", "users", {"id", "email", "password"}),
    ("lists.csv", "lists", {"id", "name", "created_at"}),
    ("members.csv", "members", {"id", "list_id", "user_id", "role"}),
    ("tasks.csv", "tasks", {"id", "list_id", "title", "done", "due", "priority", "created_at"}),
    ("tags.csv", "tags", {"id", "list_id", "name"}),
    ("task_tags.csv", "task_tags", {"id", "task_id", "tag_id"}),
]
TABLES = [table for _, table, _ in FILES]
OTHER_TABLES = ["api_tokens", "django_session"]
CHUNK = 1 << 20

CONSTRAINTS = """
    SELECT conrelid::regclass::text, conname, pg_get_constraintdef(oid)
    FROM pg_constraint
    WHERE conrelid = ANY(%s::regclass[]) AND contype IN ('p', 'u', 'f')
    ORDER BY array_position(ARRAY['p', 'u', 'f'], contype::text)
"""
INDEXES = """
    SELECT i.indexrelid::regclass::text, pg_get_indexdef(i.indexrelid)
    FROM pg_index i
    WHERE i.indrelid = ANY(%s::regclass[])
      AND NOT EXISTS (SELECT FROM pg_constraint c WHERE c.conindid = i.indexrelid)
"""


class Command(BaseCommand):
    help = __doc__

    def add_arguments(self, parser):
        parser.add_argument("folder", type=Path)

    def handle(self, folder, **options):
        missing = [name for name, _, _ in FILES if not (folder / name).is_file()]
        if missing:
            raise CommandError(f"Fichiers absents de {folder} : {', '.join(missing)}")

        self.start = time.monotonic()
        users = self.hash_users(folder / "auth_user.csv")
        # Une seule transaction : un fichier fautif laisse la base d'avant intacte.
        with transaction.atomic(), connection.cursor() as cursor:
            self.cursor = cursor
            cursor.execute("SET LOCAL maintenance_work_mem = '256MB'")
            self.load(folder, users)
        with connection.cursor() as cursor:
            cursor.execute(f"VACUUM (ANALYZE) {', '.join(TABLES + OTHER_TABLES)}")
        self.log("statistiques à jour, import terminé")

    def log(self, message):
        self.stdout.write(f"[{time.monotonic() - self.start:6.1f} s] {message}")

    def hash_users(self, path):
        with path.open(encoding="utf-8-sig", newline="") as file:
            rows = list(csv.DictReader(file))
        # argon2 rend la main à Python pendant le calcul : des fils suffisent.
        with ThreadPoolExecutor(os.cpu_count()) as pool:
            hashes = list(pool.map(make_password, (row["password"] for row in rows)))
        self.log(f"{len(rows)} mots de passe hachés")
        return [(row["id"], row["email"], hashed) for row, hashed in zip(rows, hashes, strict=True)]

    def load(self, folder, users):
        execute = self.cursor.execute
        execute(f"TRUNCATE {', '.join(TABLES + OTHER_TABLES)}")

        # Index et contraintes sont retirés puis reconstruits d'un bloc : plusieurs
        # fois plus rapide que leur mise à jour ligne à ligne.
        execute(CONSTRAINTS, [TABLES])
        constraints = self.cursor.fetchall()
        execute(INDEXES, [TABLES])
        indexes = self.cursor.fetchall()
        for table, name, _ in reversed(constraints):
            execute(f'ALTER TABLE {table} DROP CONSTRAINT "{name}" CASCADE')
        for name, _ in indexes:
            execute(f"DROP INDEX {name}")

        for filename, table, columns in FILES:
            if table == "users":
                with self.cursor.copy("COPY users (id, email, password) FROM STDIN (FREEZE)") as copy:
                    for row in users:
                        copy.write_row(row)
            else:
                self.copy_file(folder / filename, table, columns)
            self.log(f"{table} : {self.cursor.rowcount} lignes")

        keys = [c for c in constraints if not c[2].startswith("FOREIGN")]
        foreign = [c for c in constraints if c[2].startswith("FOREIGN")]
        for table, name, definition in keys:
            execute(f'ALTER TABLE {table} ADD CONSTRAINT "{name}" {definition}')
        for _, definition in indexes:
            execute(definition)
        self.log("index construits")
        for table, name, definition in foreign:
            execute(f'ALTER TABLE {table} ADD CONSTRAINT "{name}" {definition}')
        self.log("clés étrangères vérifiées")

        # Les prochains identifiants suivent ceux du fichier.
        for table in TABLES:
            execute(
                f"SELECT setval(pg_get_serial_sequence('{table}', 'id'),"
                f" COALESCE(max(id), 1), max(id) IS NOT NULL) FROM {table}"
            )

    def copy_file(self, path, table, columns):
        """Envoie le fichier tel quel à PostgreSQL, qui lit le CSV lui-même."""
        with path.open("rb") as file:
            header = file.readline().decode("utf-8-sig")
            names = [name.strip() for name in next(csv.reader(io.StringIO(header)), [])]
            if set(names) != columns or len(names) != len(columns):
                raise CommandError(f"{path.name} : colonnes attendues {sorted(columns)}, lues {names}")
            force_null = ", FORCE_NULL (due)" if table == "tasks" else ""
            statement = sql.SQL("COPY {} ({}) FROM STDIN (FORMAT csv, FREEZE" + force_null + ")").format(
                sql.Identifier(table), sql.SQL(", ").join(map(sql.Identifier, names))
            )
            try:
                with self.cursor.copy(statement) as copy:
                    while chunk := file.read(CHUNK):
                        copy.write(chunk)
            except psycopg.DataError as error:
                raise CommandError(f"{path.name} : {error}\nLa base est restée telle qu'avant.") from None
