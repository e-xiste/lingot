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
signed_url_seconds = 60    # durée d'une adresse de lecture
```

- Local par défaut : `.<base>.objects/` à côté de la base.
- Avec un seau, les octets ne passent pas par le serveur. `download` : règle jugée, puis `302` vers une adresse signée (type et nom fixés). Formulaire à fichier : envoi direct au seau après admission (règle, taille, quota), confirmé avant d'être attaché ; sans JavaScript, ou admission refusée (`503 busy`), le serveur relaie. Adresse d'envoi : 60 s au plus. Seau : CORS `PUT` + `Content-Type` depuis l'origine de l'application.
- Local : `ETag`, 304, `Range`. Objet manquant ou altéré : `500 storage`. 32 téléchargements par adresse et par compte, sinon `503 busy`.
- Quota atteint : `quota_exceeded`, rien ne reste. Un fichier en cours de rangement compte déjà ; requête coupée : l'objet est retiré. Une ligne supprimée ou un fichier remplacé rend ses octets aussitôt.
- `lingot storage <app>` (objets d'attente du seau compris, et objets du magasin attachés à aucune ligne), `... gc`, `... verify --deep` (index comptés compris), `... recount`.
- `lingot backup` embarque les objets locaux (`--skip-damaged` : code 2, sauvegarde partielle) ; `restore` les remet. Un seau se sauvegarde par sa gestion de versions.
- Base d'avant le magasin : `lingot migrate <app>` déplace les fichiers et compacte la base.
