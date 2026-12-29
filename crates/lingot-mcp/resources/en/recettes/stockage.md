# Recipe: file storage

The content of a `file` goes into an object store, under its SHA-256 fingerprint; the database keeps only the reference. Nothing to write in the source.

```toml
[uploads]
max_file_bytes = 524288000   # 4 GiB at most, streamed to disk
max_request_bytes = 525336576

[storage]
max_bytes = 10737418240      # distinct bytes of the application
max_account_bytes = 104857600  # bytes of an account's files
```

An S3-compatible bucket (Scaleway, R2, MinIO), private:

```toml
[storage]
backend = "s3"
endpoint = "https://s3.fr-par.scw.cloud"
region = "fr-par"
bucket = "mon-app-fichiers"
prefix = "prod/"
access_key = "S3_ACCESS"   # secret name: LINGOT_SECRET_S3_ACCESS
secret_key = "S3_SECRET"
signed_url_seconds = 60    # lifetime of a read address
```

- Local by default: `.<base>.objects/` next to the database.
- With a bucket, the bytes do not go through the server. `download`: policy judged, then `302` to a signed address (type and name fixed). A form with a file: sent directly to the bucket after admission (policy, size, quota), confirmed before being attached; without JavaScript, or admission refused (`503 busy`), the server relays. Upload address: 60 s at most. Bucket: CORS `PUT` + `Content-Type` from the application's origin.
- Local: `ETag`, 304, `Range`. Object missing or altered: `500 storage`. 32 downloads per address and per account, otherwise `503 busy`.
- Quota reached: `quota_exceeded`, nothing stays. A file being stored already counts; request cut: the object is removed. A deleted row or a replaced file gives its bytes back at once.
- `lingot storage <app>` (the bucket's pending objects included, and store objects attached to no row), `... gc`, `... verify --deep` (counted indexes included), `... recount`.
- `lingot backup` embeds the local objects (`--skip-damaged`: code 2, partial backup); `restore` puts them back. A bucket is backed up by its versioning.
- A database from before the store: `lingot migrate <app>` moves the files and compacts the database.
