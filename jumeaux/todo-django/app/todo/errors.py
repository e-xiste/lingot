from django.http import JsonResponse

from .jinja import render_page


def api_error(status, code):
    return JsonResponse({"error": {"code": code}}, status=status)


def _error(request, status, code, title, message):
    if request.path_info.startswith("/api/"):
        return api_error(status, code)
    return render_page(request, "error.html", {"title": title, "message": message}, status=status)


def bad_request(request, exception):
    code = str(exception) if str(exception).startswith("invalid_") else "bad_request"
    return _error(request, 400, code, "Requête invalide", "Cette adresse ou ce formulaire est mal formé.")


def forbidden(request, exception):
    return _error(request, 403, "forbidden", "Accès refusé", "Vous n’avez pas le droit de faire cela.")


def not_found(request, exception):
    return _error(request, 404, "not_found", "Introuvable", "Cette page n’existe pas, ou ne vous est pas ouverte.")


def csrf_failure(request, reason=""):
    return _error(
        request, 403, "forbidden", "Formulaire expiré", "Revenez à la page précédente, rechargez-la et réessayez."
    )


def server_error(request):
    if request.path_info.startswith("/api/"):
        return api_error(500, "internal")
    # Aucun accès à la base ici : elle est peut-être la cause de l'erreur.
    return render_page(
        request, "error.html",
        {"title": "Erreur", "message": "Le service a rencontré une erreur. Réessayez dans un instant."},
        status=500, anonymous=True,
    )  # fmt: skip
