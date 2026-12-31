"""Session et utilisateur : les deux lectures de chaque page, sans passer par l'ORM.

Tout le reste (création, rotation, expiration, déconnexion, vérification de
l'empreinte du mot de passe) est celui de django.contrib.
"""

from django.contrib.auth.backends import ModelBackend
from django.contrib.sessions.backends import db
from django.utils import timezone

from .models import User
from .queries import fetch


class SessionStore(db.SessionStore):
    def _get_session_from_db(self):
        # Un cookie forgé peut porter un caractère nul, que PostgreSQL refuse.
        rows = self.session_key.isalnum() and fetch(
            """
            SELECT session_key, session_data, expire_date FROM django_session
            WHERE session_key = %s AND expire_date > %s
            """,
            self.session_key, timezone.now(),
        )  # fmt: skip
        if rows:
            return self.model(*rows[0])
        self._session_key = None
        return None


class Backend(ModelBackend):
    def get_user(self, user_id):
        rows = fetch("SELECT id, email, password FROM users WHERE id = %s", int(user_id))
        return User(id=rows[0][0], email=rows[0][1], password=rows[0][2]) if rows else None
