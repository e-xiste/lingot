<?php

namespace App\Domain;

use Doctrine\DBAL\Connection;
use Symfony\Component\HttpFoundation\File\UploadedFile;

/** Attachments: metadata in PostgreSQL, bytes in one file per attachment under $filesDir. */
final class Attachments
{
    public const MAX_BYTES = 2097152;

    public function __construct(private readonly Db $db, private readonly string $filesDir)
    {
    }

    public function ofNote(int $noteId): array
    {
        return $this->db->c->fetchAllAssociative('SELECT id, name, size FROM attachments WHERE note_id = ? ORDER BY id', [$noteId]);
    }

    public function add(int $userId, int $noteId, ?UploadedFile $file): int
    {
        if (null === $file) {
            throw DomainError::invalid('Choose a file.');
        }
        if (\in_array($file->getError(), [\UPLOAD_ERR_INI_SIZE, \UPLOAD_ERR_FORM_SIZE], true)) {
            throw DomainError::invalid('A file can have at most 2 MiB.');
        }
        if (!$file->isValid()) {
            throw DomainError::invalid('Choose a file.');
        }
        $size = $file->getSize();
        if ($size < 1) {
            throw DomainError::invalid('The file is empty.');
        }
        if ($size > self::MAX_BYTES) {
            throw DomainError::invalid('A file can have at most 2 MiB.');
        }
        $name = $file->getClientOriginalName();
        $name = (string) preg_replace('#^.*[/\\\\]#s', '', $name); // no path
        if (!mb_check_encoding($name, 'UTF-8') || str_contains($name, "\0") || '' === $name || mb_strlen($name) > 255) {
            throw DomainError::invalid('The file name must have 1 to 255 characters.');
        }

        return $this->db->tx(function (Connection $c) use ($userId, $noteId, $file, $name, $size): int {
            $row = $c->fetchAssociative(
                'SELECT n.attachment_count, m.role FROM notes n LEFT JOIN members m ON m.notebook_id = n.notebook_id AND m.user_id = ?
                 WHERE n.id = ? FOR UPDATE OF n',
                [$userId, $noteId],
            );
            if (false === $row) {
                throw DomainError::notFound();
            }
            Db::need($row['role'], 'editor');
            if ($row['attachment_count'] >= 10) {
                throw DomainError::invalid('A note has at most 10 attachments.');
            }
            $id = (int) $c->fetchOne('INSERT INTO attachments (note_id, name, size) VALUES (?, ?, ?) RETURNING id', [$noteId, $name, $size]);
            $c->executeStatement('UPDATE notes SET attachment_count = attachment_count + 1 WHERE id = ?', [$noteId]);
            $file->move($this->filesDir, (string) $id);

            return $id;
        });
    }

    /** The attachment if the user is a member of its notebook. */
    public function get(int $userId, int $id): array
    {
        $row = $this->db->c->fetchAssociative(
            'SELECT a.id, a.note_id, a.name, a.size FROM attachments a JOIN notes n ON n.id = a.note_id
             JOIN members m ON m.notebook_id = n.notebook_id AND m.user_id = ? WHERE a.id = ?',
            [$userId, $id],
        );
        if (false === $row) {
            throw DomainError::notFound();
        }
        $row['path'] = $this->filesDir.'/'.$row['id'];

        return $row;
    }

    public function remove(int $userId, int $noteId, int $id): void
    {
        $this->db->tx(function (Connection $c) use ($userId, $noteId, $id): void {
            $row = $c->fetchAssociative(
                'SELECT m.role FROM notes n LEFT JOIN members m ON m.notebook_id = n.notebook_id AND m.user_id = ? WHERE n.id = ? FOR UPDATE OF n',
                [$userId, $noteId],
            );
            if (false === $row) {
                throw DomainError::notFound();
            }
            Db::need($row['role'], 'editor');
            if (0 === $c->executeStatement('DELETE FROM attachments WHERE id = ? AND note_id = ?', [$id, $noteId])) {
                throw DomainError::notFound();
            }
            $c->executeStatement('UPDATE notes SET attachment_count = attachment_count - 1 WHERE id = ?', [$noteId]);
        });
        $this->unlink([$id]);
    }

    /** @param list<int> $ids */
    public function unlink(array $ids): void
    {
        foreach ($ids as $id) {
            @unlink($this->filesDir.'/'.(int) $id);
        }
    }
}
