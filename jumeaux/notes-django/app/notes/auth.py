"""Sessions et jetons d'API : la base ne garde que leur empreinte SHA-256."""

import hashlib
import secrets
from datetime import timedelta
from functools import wraps

from django.conf import settings
from django.contrib.auth.hashers import check_password, make_password
from django.db import IntegrityError, transaction
from django.http import HttpResponseRedirect
from django.middleware.csrf import rotate_token

from . import queries
from .models import ApiToken, Session, User
from .rules import Invalid, now

COOKIE = "session"


def digest(secret):
    return hashlib.sha256(secret.encode("utf-8", "replace")).digest()


def load_user(request):
    cookie = request.COOKIES.get(COOKIE)
    request.user = queries.user_of_session(digest(cookie)) if cookie else None
    return request.user


def signed_in(view):
    @wraps(view)
    def wrapper(request, *args, **kwargs):
        if not load_user(request):
            return HttpResponseRedirect("/login")
        return view(request, *args, **kwargs)

    return wrapper


def sign_up(email, password, name):
    if len(password) < 8:
        raise Invalid("Mot de passe : 8 caractères au moins.")
    encoded = make_password(password)
    try:
        with transaction.atomic():
            return User.objects.create(email=email, password=encoded, name=name).id
    except IntegrityError:
        raise Invalid("Cette adresse a déjà un compte.") from None


def check_login(email, password):
    user = User.objects.filter(email=email).first()

    def upgrade(raw):
        user.password = make_password(raw)
        user.save(update_fields=["password"])

    if user is None:
        make_password(password)  # même durée qu'un compte connu
    elif check_password(password, user.password, upgrade):
        return user.id
    raise Invalid("Adresse ou mot de passe incorrect.")


def open_session(request, user_id):
    secret = secrets.token_urlsafe(32)
    lifetime = timedelta(days=settings.SESSION_DAYS)
    instant = now()
    Session.objects.filter(user_id=user_id, expires_at__lt=instant).delete()
    Session.objects.create(key=digest(secret), user_id=user_id, expires_at=instant + lifetime)
    rotate_token(request)
    response = HttpResponseRedirect("/")
    response.set_cookie(
        COOKIE, secret, max_age=lifetime, httponly=True, samesite="Lax", secure=settings.SECURE_COOKIES
    )
    return response


def close_session(request):
    if cookie := request.COOKIES.get(COOKIE):
        Session.objects.filter(key=digest(cookie)).delete()
    response = HttpResponseRedirect("/login")
    response.delete_cookie(COOKIE, samesite="Lax")
    return response


def create_token(user_id):
    token = secrets.token_urlsafe(32)
    ApiToken.objects.create(key=digest(token), user_id=user_id, created_at=now())
    return token
