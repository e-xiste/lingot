from django.contrib.auth import middleware as auth
from django.db import IntegrityError
from django.http import HttpResponseRedirect
from psycopg.errors import ForeignKeyViolation

from .errors import not_found


class LoginRequiredMiddleware(auth.LoginRequiredMiddleware):
    """Toute vue exige une session, sauf celles marquées `login_not_required`."""

    def handle_no_permission(self, request, view_func):
        return HttpResponseRedirect("/login")


class VanishedParentMiddleware:
    """La liste ou la tâche a été supprimée entre la vérification et l'écriture."""

    def __init__(self, get_response):
        self.get_response = get_response

    def __call__(self, request):
        return self.get_response(request)

    def process_exception(self, request, exception):
        if isinstance(exception, IntegrityError) and isinstance(exception.__cause__, ForeignKeyViolation):
            return not_found(request, exception)
        return None
