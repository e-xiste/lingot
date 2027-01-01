from django.conf import settings

HEADERS = {
    "X-Content-Type-Options": "nosniff",
    "X-Frame-Options": "DENY",
    "Referrer-Policy": "same-origin",
    "Cache-Control": "private, no-store",
    "Content-Security-Policy": "default-src 'none'; style-src 'self'; img-src 'self'; "
    "form-action 'self'; base-uri 'none'; frame-ancestors 'none'",
}


def outer(get_response):
    """Refuse d'emblée un corps démesuré ; pose les en-têtes de sécurité."""
    from .views import too_large

    def middleware(request):
        length = request.META.get("CONTENT_LENGTH") or "0"
        if length.isdecimal() and int(length) > settings.MAX_REQUEST_BYTES:
            response = too_large(request)
        else:
            response = get_response(request)
        if response.headers.get("Content-Encoding") == "identity":
            del response.headers["Content-Encoding"]
        for name, value in HEADERS.items():
            response.headers.setdefault(name, value)
        return response

    return middleware
