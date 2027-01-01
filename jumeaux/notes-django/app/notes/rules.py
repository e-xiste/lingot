"""Règles de saisie du cahier (3.1 à 3.8) et erreurs du domaine."""

import base64
import binascii
import re
import unicodedata
from datetime import UTC, date, datetime

MAX_KEYWORDS = 10
MAX_ATTACHMENTS = 10
MAX_ATTACHMENT_BYTES = 2 * 1024 * 1024
MAX_ID = 2**63 - 1


class NotFound(Exception):
    pass


class Forbidden(Exception):
    pass


class Invalid(Exception):
    status = 422


class Conflict(Exception):
    status = 409


def today():
    return datetime.now(UTC).date()


def now():
    return datetime.now(UTC).replace(microsecond=0)


def lower(text):
    """Minuscules Unicode simples : ni sigma final, ni décomposition de İ (comme lower() en C.UTF-8)."""
    return text.replace("İ", "i").replace("Σ", "σ").lower()


def clean(value, least, most, label):
    if not isinstance(value, str) or "\0" in value:
        raise Invalid(f"{label} : texte invalide.")
    value = value.replace("\r\n", "\n").replace("\r", "\n").strip(" \t\n")
    if not least <= len(value) <= most:
        raise Invalid(f"{label} : de {least} à {most} caractères.")
    return value


def clean_email(value):
    value = lower(clean(value, 3, 500, "Adresse e-mail"))
    if not re.fullmatch(r"[^\s@]+@[^\s@]+", value):
        raise Invalid("Adresse e-mail invalide.")
    return value


def clean_role(value):
    if value not in ("editor", "reader"):
        raise Invalid("Rôle invalide.")
    return value


def clean_date(value):
    if isinstance(value, str) and re.fullmatch(r"[0-9]{4}-[0-9]{2}-[0-9]{2}", value):
        try:
            return date.fromisoformat(value)
        except ValueError:
            pass
    raise Invalid("Date invalide.")


def clean_keyword(value):
    word = lower(clean(value, 1, 30, "Mot-clé"))
    if not all(c in "-_" or unicodedata.category(c)[0] == "L" or c.isdecimal() for c in word):
        raise Invalid("Mot-clé : lettres, chiffres, « - » et « _ » seulement.")
    return word


def clean_keywords(values):
    if not isinstance(values, list):
        raise Invalid("Liste de mots-clés invalide.")
    words = sorted({clean_keyword(v) for v in values})
    if len(words) > MAX_KEYWORDS:
        raise Invalid(f"Une note porte au plus {MAX_KEYWORDS} mots-clés.")
    return words


def clean_term(value):
    term = clean(value, 2, 100, "Recherche")
    words = [w for w in re.split(r"[ \t\n]+", term) if w]
    if len(words) > 5 or any(len(w) < 2 for w in words):
        raise Invalid("Recherche : 1 à 5 mots de 2 caractères au moins.")
    return list(dict.fromkeys(lower(w) for w in words))


def clean_file_name(name):
    if not name.strip() or len(name) > 255 or any(unicodedata.category(c) == "Cc" for c in name):
        raise Invalid("Nom de fichier : de 1 à 255 caractères.")
    return name


# Curseurs : « sorte:valeurs » en base64. Tout ce qui n'a pas la forme attendue est refusé.
CURSORS = {
    "n": r"n:([01]):([0-9]{1,12}):([0-9]{1,18})",  # épinglée, instant, note
    "s": r"s:([0-9]{1,12}):([0-9]{1,18})",  # instant, note
    "r": r"r:([0-9]{4}-[0-9]{2}-[0-9]{2}):([0-9]{1,18})",  # rappel, note
    "v": r"v:([0-9]{1,9})",  # version
}


def encode_cursor(*parts):
    parts = [
        str(int(p.timestamp())) if isinstance(p, datetime)
        else str(int(p)) if isinstance(p, bool)
        else str(p)
        for p in parts
    ]
    return base64.urlsafe_b64encode(":".join(parts).encode()).decode().rstrip("=")


def decode_cursor(kind, value):
    if value is None:
        return None
    try:
        if not re.fullmatch(r"[A-Za-z0-9_-]{4,80}", value):
            raise ValueError
        text = base64.urlsafe_b64decode(value + "=" * (-len(value) % 4)).decode("ascii")
        parts = re.fullmatch(CURSORS[kind], text).groups()
        if kind == "v":
            return (int(parts[0]),)
        if kind == "r":
            return date.fromisoformat(parts[0]), int(parts[1])
        head = (parts[0] == "1",) if kind == "n" else ()
        return *head, datetime.fromtimestamp(int(parts[-2]), UTC), int(parts[-1])
    except (ValueError, AttributeError, OverflowError, OSError, binascii.Error):
        raise Invalid("Curseur invalide.") from None
