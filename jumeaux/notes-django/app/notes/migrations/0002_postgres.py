from django.contrib.postgres.operations import TrigramExtension
from django.db import migrations


class Migration(migrations.Migration):
    dependencies = [("notes", "0001_initial")]

    operations = [
        TrigramExtension(),
        # Même expression que queries.TEXT. En C.UTF-8 intégré, lower() est la conversion simple.
        migrations.RunSQL(
            r"""CREATE INDEX notes_text ON notes
                USING gin (lower(title || E'\n' || body) gin_trgm_ops)
                WITH (fastupdate = off) WHERE is_large""",
            "DROP INDEX notes_text",
        ),
        migrations.RunSQL(
            "ALTER TABLE attachments ALTER COLUMN data SET STORAGE EXTERNAL",
            migrations.RunSQL.noop,
        ),
    ]
