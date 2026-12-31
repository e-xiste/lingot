from django.http import HttpResponse
from django.middleware.csrf import get_token
from django.template import engines
from django.templatetags.static import static
from jinja2 import Environment
from markupsafe import Markup


def environment(**options):
    options |= {"trim_blocks": True, "lstrip_blocks": True, "auto_reload": False}
    env = Environment(**options)
    env.globals["static"] = static
    env.globals["PRIORITIES"] = [("low", "Basse"), ("normal", "Normale"), ("high", "Haute")]
    return env


def render_page(request, template, context=None, status=200, anonymous=False):
    context = dict(context or ())
    context["user"] = None if anonymous or not request.user.is_authenticated else request.user
    # Un seul masquage du jeton par page, partagé par tous ses formulaires.
    context["csrf"] = Markup('<input type="hidden" name="csrfmiddlewaretoken" value="{}">').format(get_token(request))
    html = engines["jinja2"].env.get_template(template).render(context)
    return HttpResponse(html, status=status, headers={"Cache-Control": "private, no-store"})
