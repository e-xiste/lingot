"""Travaux de l'import exécutés dans des processus à part, sans Django."""

import base64
import hashlib
import secrets

IMPORT_ITERATIONS = 1000


def hash_imported(passwords):
    """Format PBKDF2 de Django, à coût réduit : la première connexion rehache en Argon2id."""
    encoded = []
    for password in passwords:
        salt = secrets.token_hex(11)
        key = hashlib.pbkdf2_hmac("sha256", password.encode(), salt.encode(), IMPORT_ITERATIONS)
        encoded.append(f"pbkdf2_sha256${IMPORT_ITERATIONS}${salt}${base64.b64encode(key).decode()}")
    return encoded


def count_notes(path):
    """Nombre de notes de chaque carnet."""
    import csv
    from collections import Counter

    with open(path, newline="", encoding="utf-8") as file:
        reader = csv.reader(file)
        column = next(reader).index("notebook_id")
        return Counter(row[column] for row in reader)
