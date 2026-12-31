"""Import de l'annexe C, en une transaction : les index et contraintes sont retirés, les fichiers
chargés par COPY, puis tout est reconstruit. En cas d'échec, les données précédentes restent."""

import csv
import json
import sys
import time
from collections import Counter, defaultdict
from concurrent.futures import ProcessPoolExecutor
from itertools import batched
from pathlib import Path

from django.core.management.base import BaseCommand, CommandError
from django.db import connection, transaction

from notes.import_jobs import count_notes, hash_imported
from notes.rules import lower
from notes.services import LARGE_NOTEBOOK

LOADED = ["users", "notebooks", "members", "notes"]
TABLES = [*LOADED, "note_versions", "attachments", "sessions", "api_tokens"]
csv.field_size_limit(10_000_000)


def escape(text):
    """Un texte au format de COPY."""
    return text.replace("\\", r"\\").replace("\n", r"\n").replace("\r", r"\r").replace("\t", r"\t")


class Command(BaseCommand):
    help = "Vide la base puis charge users, notebooks, members, notes et note_keywords (.csv)."

    def add_arguments(self, parser):
        parser.add_argument("folder", type=Path)

    def handle(self, folder, **options):
        self.folder, self.start = folder, time.monotonic()
        for name in [*LOADED, "note_keywords"]:
            if not (folder / f"{name}.csv").is_file():
                raise CommandError(f"Fichier absent : {folder / name}.csv")
        with ProcessPoolExecutor(3) as pool, transaction.atomic(), connection.cursor() as self.sql:
            sizes = pool.submit(count_notes, folder / "notes.csv")
            users = self.read("users")
            hashes = [
                pool.submit(hash_imported, [u["password"] for u in users[i : i + 500]])
                for i in range(0, len(users), 500)
            ]
            self.sql.execute("SET LOCAL maintenance_work_mem = '768MB'")
            self.sql.execute("SET LOCAL synchronize_seqscans = off")
            rebuild = self.drop_indexes()
            self.sql.execute(f"TRUNCATE {', '.join(TABLES)} RESTART IDENTITY")
            keywords = self.load_keywords()
            self.log("mots-clés lus")
            sizes = sizes.result()
            large = {id for id, count in sizes.items() if count >= LARGE_NOTEBOOK}
            words = self.load_notes(keywords, large)
            del keywords
            self.log("notes chargées")
            self.load_notebooks(sizes, words, large)
            self.load_members()
            encoded = (h for job in hashes for h in job.result())
            self.copy(
                "users (id, email, password, name)",
                (
                    (u["id"], escape(lower(u["email"])), h, escape(u["name"]))
                    for u, h in zip(users, encoded, strict=True)
                ),
            )
            self.log("carnets, membres et comptes chargés")
            for statement in rebuild:
                self.sql.execute(statement)
            self.log("index et contraintes reconstruits")
            for table in ("users", "notebooks", "notes"):
                self.sql.execute(
                    f"SELECT setval(pg_get_serial_sequence('{table}', 'id'),"
                    f" (SELECT coalesce(max(id), 0) + 1 FROM {table}), false)"
                )
            self.sql.execute(f"ANALYZE {', '.join(TABLES)}")
            self.log("statistiques")
        self.log("import terminé")

    def log(self, message):
        print(f"[{time.monotonic() - self.start:6.1f} s] {message}", file=sys.stderr, flush=True)

    def read(self, name):
        with open(self.folder / f"{name}.csv", newline="", encoding="utf-8") as file:
            return list(csv.DictReader(file))

    def drop_indexes(self):
        """Retire index, clés et contraintes des tables chargées ; rend de quoi les recréer."""
        self.sql.execute(
            "SELECT conrelid::regclass::text, conname, pg_get_constraintdef(oid) FROM pg_constraint"
            " WHERE conrelid = ANY(%s::regclass[]) AND contype IN ('f', 'p', 'u')"
            " ORDER BY contype = 'f' DESC",
            [TABLES],
        )
        constraints = self.sql.fetchall()
        for table, name, _ in constraints:
            self.sql.execute(f'ALTER TABLE {table} DROP CONSTRAINT "{name}"')
        self.sql.execute(
            "SELECT indexrelid::regclass::text, pg_get_indexdef(indexrelid) FROM pg_index"
            " WHERE indrelid = ANY(%s::regclass[])",
            [TABLES],
        )
        indexes = self.sql.fetchall()
        for name, _ in indexes:
            self.sql.execute(f"DROP INDEX {name}")
        # Clés d'abord, clés étrangères à la fin.
        added = [f'ALTER TABLE {t} ADD CONSTRAINT "{n}" {d}' for t, n, d in reversed(constraints)]
        keys = sum(" FOREIGN KEY " not in a for a in added)
        return [*added[:keys], *(definition for _, definition in indexes), *added[keys:]]

    def copy(self, target, rows):
        """COPY FREEZE : la table vient d'être vidée dans la même transaction. Format texte, écrit
        à la main : csv.writer coûte dix fois plus sur des textes longs."""
        with self.sql.copy(f"COPY {target} FROM STDIN (FREEZE)") as copy:
            for batch in batched(rows, 2000):
                copy.write("".join(["\t".join(row) + "\n" for row in batch]).encode())

    def load_keywords(self):
        found = defaultdict(list)
        with open(self.folder / "note_keywords.csv", newline="", encoding="utf-8") as file:
            reader = csv.reader(file)
            header = next(reader)
            note, word = header.index("note_id"), header.index("word")
            for row in reader:
                found[row[note]].append(sys.intern(row[word]))
        return found

    def load_notes(self, keywords, large):
        """Charge les notes ; rend le compte des mots-clés de chaque carnet."""
        words = defaultdict(Counter)

        def rows(reader, order):
            for row in reader:
                id, book, author, title, body, pinned, remind, created, updated = [row[i] for i in order]
                marks = keywords.get(id)
                if marks:
                    marks.sort()
                    words[book].update(marks)
                    marks = "{" + ",".join(marks) + "}"
                yield (
                    id, book, author, author, escape(title), escape(body), pinned, remind or r"\N",
                    created, updated, marks or "{}", "t" if book in large else "f", "1", "0",
                )

        columns = "id notebook_id author_id title body pinned remind_on created_at updated_at".split()
        with open(self.folder / "notes.csv", newline="", encoding="utf-8") as file:
            reader = csv.reader(file)
            header = next(reader)
            self.copy(
                "notes (id, notebook_id, author_id, version_author_id, title, body, pinned, remind_on,"
                " created_at, updated_at, keywords, is_large, version, attachment_count)",
                rows(reader, [header.index(c) for c in columns]),
            )
        return words

    def load_notebooks(self, sizes, words, large):
        self.copy(
            "notebooks (id, name, created_at, note_count, keyword_counts, is_large)",
            (
                (
                    b["id"], escape(b["name"]), b["created_at"], str(sizes[b["id"]]),
                    json.dumps(words.get(b["id"], {}), ensure_ascii=False),
                    "t" if b["id"] in large else "f",
                )
                for b in self.read("notebooks")
            ),
        )

    def load_members(self):
        self.copy(
            "members (notebook_id, user_id, role)",
            ((m["notebook_id"], m["user_id"], m["role"]) for m in self.read("members")),
        )
