"""Règles de saisie, communes aux pages et à l'API."""

import re
from datetime import date

from django.conf import settings
from django.core.exceptions import ValidationError
from django.core.validators import validate_email

from .models import Priority

TITLE_MAX = 200
LIST_NAME_MAX = 200
TAG_MAX = 50
TAGS_PER_TASK = 20

_ISO_DATE = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}")
# PostgreSQL refuse le caractère nul ; un demi-caractère UTF-16 (JSON) ne s'encode pas.
_UNSTORABLE = re.compile("[\0\ud800-\udfff]")


def _text(value, limit, code, what):
    value = value.strip() if isinstance(value, str) else ""
    if not value:
        raise ValidationError(f"{what} est obligatoire.", code)
    if len(value) > limit:
        raise ValidationError(f"{what} dépasse {limit} caractères.", code)
    if _UNSTORABLE.search(value):
        raise ValidationError(f"{what} contient un caractère interdit.", code)
    return value


def clean_title(value):
    return _text(value, TITLE_MAX, "invalid_title", "Le titre")


def clean_list_name(value):
    return _text(value, LIST_NAME_MAX, "invalid_name", "Le nom de la liste")


def clean_tag_name(value):
    return _text(value, TAG_MAX, "invalid_tag", "Le nom de l’étiquette")


def clean_due(value):
    """'AAAA-MM-JJ' -> date ; None ou '' -> None."""
    if value is None or value == "":
        return None
    if isinstance(value, str) and _ISO_DATE.fullmatch(value):
        try:
            return date.fromisoformat(value)
        except ValueError:
            pass
    raise ValidationError("L’échéance n’est pas une date valide (AAAA-MM-JJ).", "invalid_due")


def clean_priority(value):
    if isinstance(value, str) and value in Priority.values:
        return value
    raise ValidationError("La priorité doit être low, normal ou high.", "invalid_priority")


def clean_email(value):
    value = _text(value, 254, "invalid_email", "L’adresse e-mail")
    try:
        validate_email(value)
    except ValidationError:
        raise ValidationError("L’adresse e-mail n’est pas valide.", "invalid_email") from None
    return value


def clean_new_password(value):
    if len(value) < settings.PASSWORD_MIN_LENGTH:
        raise ValidationError(
            f"Le mot de passe doit compter au moins {settings.PASSWORD_MIN_LENGTH} caractères.",
            "invalid_password",
        )
    return value
