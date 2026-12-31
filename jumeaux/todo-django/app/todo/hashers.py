from django.contrib.auth.hashers import Argon2PasswordHasher


class OwaspArgon2Hasher(Argon2PasswordHasher):
    """Argon2id au réglage recommandé par l'OWASP (19 Mio, 2 passes, 1 fil).

    Les 100 Mio par vérification du réglage de Django pèseraient sur la mémoire
    d'un serveur qui reçoit plusieurs connexions à la fois.
    """

    memory_cost = 19_456
    time_cost = 2
    parallelism = 1
