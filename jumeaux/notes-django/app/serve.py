"""Prépare la base si son schéma n'est pas à jour, puis laisse la place à Granian."""

import os
import sys
from pathlib import Path

import psycopg

here = Path(__file__).parent
latest = max(p.stem for p in (here / "notes/migrations").glob("0*.py"))
try:
    with psycopg.connect("") as db:  # PGHOST, PGPORT, PGUSER, PGPASSWORD, PGDATABASE
        ready = db.execute(
            "SELECT 1 FROM django_migrations WHERE app = 'notes' AND name = %s", (latest,)
        ).fetchone()
except psycopg.errors.UndefinedTable:
    ready = None
if not ready:
    os.environ["DJANGO_SETTINGS_MODULE"] = "config.settings"
    import django
    from django.core.management import call_command

    django.setup()
    call_command("migrate", verbosity=0)
if sys.argv[1:] == ["prepare"]:
    sys.exit()

granian = str(Path(sys.executable).with_name("granian"))
os.execv(
    granian,
    [
        granian, "--interface", "wsgi", "--http", "1", "--no-ws",
        "--host", os.environ.get("HOST", "0.0.0.0"), "--port", os.environ.get("PORT", "8080"),
        "--workers", os.environ.get("WORKERS", "4"), "--blocking-threads", os.environ.get("THREADS", "2"),
        "--backlog", "2048", "--backpressure", "1024", "--backpressure-timeout", "10000",
        "--respawn-failed-workers", "--workers-kill-timeout", "10", "--log-level", "warning",
        "--static-path-mount", str(here / "static"), "--static-path-expires", "31536000",
        "--working-dir", str(here), "config.wsgi:application",
    ],
)
