import json
from functools import lru_cache
from pathlib import Path

from django.conf import settings
from django.http import HttpResponse
from django.middleware.csrf import get_token
from django.template import engines
from jinja2 import Environment
from markupsafe import Markup


def instant(value):
    return value.isoformat()[:19] + "Z"


def size(value):
    if value < 1024:
        return f"{value} o"
    if value < 1024 * 1024:
        return f"{value / 1024:.1f} Kio".replace(".", ",")
    return f"{value / 1024 / 1024:.1f} Mio".replace(".", ",")


def environment(**options):
    env = Environment(**options)
    env.filters.update(instant=instant, human=lambda v: v.strftime("%d/%m/%Y %H:%M"), size=size)
    env.globals.update(
        css=settings.CSS_URL, roles={"owner": "propriétaire", "editor": "éditeur", "reader": "lecteur"}
    )
    return env


def page(request, template, status=200, error=None, **context):
    """Rend un gabarit Jinja ; `error` s'affiche dans `form-error`."""
    html = engines["jinja2"].env.get_template(template).render(
        context, user=request.user, csrf=get_token(request), error=error
    )
    return HttpResponse(html, status=status)


@lru_cache(maxsize=64)
def keyword_filters(counts):
    """Les liens de filtre d'un carnet. Clé du cache : le JSON des compteurs, donc jamais périmé."""
    html = engines["jinja2"].env.get_template("filters.html").render(counts=sorted(json.loads(counts).items()))
    return Markup(html)


def preload():
    env = engines["jinja2"].env
    for path in Path(__file__).with_name("templates").glob("*.html"):
        env.get_template(path.name)
