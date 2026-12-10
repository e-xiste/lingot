# Recette : stockage des fichiers

Le contenu d'un `file` va dans un magasin d'objets, sous son empreinte SHA-256 ; la base ne garde que la référence. Rien à écrire dans la source.

```toml
[uploads]
max_file_bytes = 524288000   # 4 Gio au plus, reçu en flux sur le disque
max_request_bytes = 525336576

[storage]
max_bytes = 10737418240      # octets distincts de l'application
max_account_bytes = 104857600  # octets des fichiers d'un compte
```

Seau compatible S3 (Scaleway, R2, MinIO), privé :

```toml
[storage]
backend = "s3"
endpoint = "https://s3.fr-par.scw.cloud"
region = "fr-par"
bucket = "mon-app-fichiers"
prefix = "prod/"
access_key = "S3_ACCESS"   # nom du secret : LINGOT_SECRET_S3_ACCESS
secret_key = "S3_SECRET"
```

- Local par défaut : `.<base>.objects/` à côté de la base. Même contenu, un seul objet.
- Le serveur relaie chaque lecture sous la règle de la vue : aucune adresse du seau ne sort.
- `download` : `ETag` = empreinte, 304, `Range` (206, 416). Objet altéré : réponse coupée (rien ne part s'il fait 4 Mio au plus). 32 téléchargements à la fois par adresse et par compte, sinon `503 busy`.
- Quota atteint : l'action est défaite, code `quota_exceeded` ; rien ne reste sur le disque.
- Ramasse-miettes horaire des objets sans ligne ; `lingot storage <app>`, `... gc`, `... verify --deep`.
- `lingot backup` embarque les objets locaux (`--skip-damaged` : sans un objet abîmé, code 2) ; `restore` le remet ; `verify` nomme sa ligne. Un seau se sauvegarde par sa gestion de versions.
- Base d'avant le magasin : `lingot migrate <app>` déplace les fichiers et compacte la base.
