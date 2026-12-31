import os

os.environ.setdefault("DJANGO_SETTINGS_MODULE", "config.settings")

import django  # noqa: E402

django.setup()

from django.core.handlers.wsgi import WSGIHandler  # noqa: E402

from notes.uploads import NotesRequest  # noqa: E402


class Handler(WSGIHandler):
    request_class = NotesRequest


application = Handler()

# Charge les vues et les gabarits avant la première requête.
from notes import render, urls  # noqa: E402,F401

render.preload()
