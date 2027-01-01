import hashlib
import os
from pathlib import Path

BASE_DIR = Path(__file__).resolve().parent.parent
env = os.environ.get

DEBUG = False
SECRET_KEY = os.environ["SECRET_KEY"]
ALLOWED_HOSTS = env("ALLOWED_HOSTS", "*").split(",")
SECURE_COOKIES = env("SECURE_COOKIES", "0") == "1"  # à activer derrière du HTTPS

INSTALLED_APPS = ["django.contrib.postgres", "notes"]
MIDDLEWARE = [
    "notes.middleware.outer",
    "django.middleware.gzip.GZipMiddleware",
    "django.middleware.csrf.CsrfViewMiddleware",
]
ROOT_URLCONF = "notes.urls"
APPEND_SLASH = False
TEMPLATES = [
    {
        "BACKEND": "django.template.backends.jinja2.Jinja2",
        "APP_DIRS": False,
        "DIRS": [BASE_DIR / "notes" / "templates"],
        "OPTIONS": {
            "environment": "notes.render.environment",
            "trim_blocks": True,
            "lstrip_blocks": True,
            "auto_reload": False,
        },
    }
]

DATABASES = {
    "default": {
        "ENGINE": "django.db.backends.postgresql",
        "HOST": env("PGHOST", "127.0.0.1"),
        "PORT": env("PGPORT", "5440"),
        "NAME": env("PGDATABASE", "notes"),
        "USER": env("PGUSER", "notes"),
        "PASSWORD": env("PGPASSWORD", ""),
        "CONN_MAX_AGE": None,  # une connexion gardée par fil d'exécution
        "OPTIONS": {
            "server_side_binding": True,
            "prepare_threshold": 2,  # Django désactive par défaut la préparation
            # Sans cela PostgreSQL replanifie chaque requête préparée : 1,2 ms pour lire une note
            # au lieu de 0,2 ms. Les requêtes dont le plan dépend des valeurs passent par
            # `queries.fetch(..., generic=False)`.
            "options": "-c plan_cache_mode=force_generic_plan",
        },
    }
}
DEFAULT_AUTO_FIELD = "django.db.models.BigAutoField"

# Inscription : Argon2id aux réglages de Django. PBKDF2 ne sert qu'aux comptes importés,
# rehachés en Argon2id à leur première connexion.
PASSWORD_HASHERS = [
    "django.contrib.auth.hashers.Argon2PasswordHasher",
    "django.contrib.auth.hashers.PBKDF2PasswordHasher",
]
SESSION_DAYS = 30

CSRF_COOKIE_HTTPONLY = True
CSRF_COOKIE_SAMESITE = "Lax"
CSRF_COOKIE_SECURE = SECURE_COOKIES
CSRF_FAILURE_VIEW = "notes.views.csrf_failure"

FILE_UPLOAD_HANDLERS = [
    "notes.uploads.NamedMemoryHandler",
    "django.core.files.uploadhandler.TemporaryFileUploadHandler",
]
MAX_REQUEST_BYTES = 50 * 1024 * 1024

USE_TZ = True
TIME_ZONE = "UTC"
USE_I18N = False
CSS_URL = "/static/app.css?v=" + hashlib.sha256((BASE_DIR / "static/app.css").read_bytes()).hexdigest()[:10]

LOGGING = {
    "version": 1,
    "disable_existing_loggers": False,
    "handlers": {"console": {"class": "logging.StreamHandler"}},
    "loggers": {
        "django": {"handlers": ["console"], "level": "ERROR", "propagate": False},
    },
}
