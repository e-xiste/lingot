<?php

namespace App\Domain;

use Doctrine\DBAL\Connection;

/** Notes, versions, keywords, reminders and search. */
final class Notes
{
    private const COLS = 'n.id, n.notebook_id, n.title, n.body, n.version, n.created_at, n.updated_at, n.pinned,
        n.remind_on, n.attachment_count, u.email AS author_email, u.name AS author_name';

    public function __construct(
        private readonly Db $db,
        private readonly Cursor $cursor,
        private readonly Attachments $attachments,
    ) {
    }

    /** @return array{rows: list<array>, next: ?string} */
    public function list(int $userId, int $notebookId, bool $pinnedOnly, ?string $keyword, ?string $cursor, int $limit): array
    {
        $this->db->role($userId, $notebookId);
        $after = $this->cursor->decode('notes', $cursor, 3);
        $p = ['nb' => $notebookId, 'lim' => $limit + 1];
        // The LIMIT sits in a subquery: the planner then joins 21 rows, not its estimate of the notebook size.
        if (null !== $keyword) {
            $p['w'] = Text::lower($keyword);
            $inner = 'SELECT note_id AS id, pinned, updated_at FROM note_keywords k WHERE k.notebook_id = :nb AND k.word = :w'
                .($pinnedOnly ? ' AND k.pinned' : '')
                .(null !== $after ? ' AND (k.pinned, k.updated_at, k.note_id) < (CAST(:p AS boolean), CAST(:u AS timestamptz), CAST(:i AS bigint))' : '')
                .' ORDER BY k.pinned DESC, k.updated_at DESC, k.note_id DESC LIMIT :lim';
        } else {
            $inner = 'SELECT id, pinned, updated_at FROM notes n WHERE n.notebook_id = :nb'
                .($pinnedOnly ? ' AND n.pinned' : '')
                .(null !== $after ? ' AND (n.pinned, n.updated_at, n.id) < (CAST(:p AS boolean), CAST(:u AS timestamptz), CAST(:i AS bigint))' : '')
                .' ORDER BY n.pinned DESC, n.updated_at DESC, n.id DESC LIMIT :lim';
        }
        $sql = 'SELECT '.self::COLS.' FROM ('.$inner.') x JOIN notes n ON n.id = x.id JOIN users u ON u.id = n.author_id
            ORDER BY x.pinned DESC, x.updated_at DESC, x.id DESC';
        if (null !== $after) {
            [$ap, $au, $ai] = $after;
            if (!\is_bool($ap) || !\is_string($au) || !\is_int($ai)) {
                throw DomainError::invalid('The cursor is not valid.');
            }
            $p += ['p' => Db::bool($ap), 'u' => $au, 'i' => $ai];
        }

        return $this->page($this->db->all($sql, $p), $limit, 'notes',
            fn (array $r) => [$r['pinned'], $r['updated_at'], $r['id']]);
    }

    /** Keywords of a notebook with their note counts, alphabetical. */
    public function notebookKeywords(int $notebookId): array
    {
        return $this->db->all(
            'SELECT word, count FROM notebook_keywords WHERE notebook_id = ? AND count > 0 ORDER BY word',
            [$notebookId],
        );
    }

    /** @return array{0: array, 1: string} the note and the caller's role */
    public function get(int $userId, int $noteId): array
    {
        $row = $this->db->row(
            'SELECT '.self::COLS.', m.role FROM notes n JOIN users u ON u.id = n.author_id
             JOIN members m ON m.notebook_id = n.notebook_id AND m.user_id = ? WHERE n.id = ?',
            [$userId, $noteId],
        );
        if (false === $row) {
            throw DomainError::notFound();
        }
        $this->withKeywords($row);

        return [$row, $row['role']];
    }

    public function create(int $userId, int $notebookId, mixed $title, mixed $body, mixed $pinned = false, mixed $remindOn = null, mixed $keywords = []): int
    {
        $this->db->role($userId, $notebookId, 'editor');
        $title = Text::field($title, 'title', 1, 120);
        $body = Text::field($body, 'text', 0, 20000);
        if (!\is_bool($pinned)) {
            throw DomainError::invalid('pinned must be true or false.');
        }
        $remindOn = Text::date($remindOn);
        $keywords = Text::keywords($keywords);
        $now = Text::now();

        return $this->db->tx(function (Connection $c) use ($userId, $notebookId, $title, $body, $pinned, $remindOn, $keywords, $now): int {
            $id = (int) $c->fetchOne(
                'INSERT INTO notes (notebook_id, author_id, title, body, pinned, remind_on, created_at, updated_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?) RETURNING id',
                [$notebookId, $userId, $title, $body, Db::bool($pinned), $remindOn, $now, $now],
            );
            $this->addWords($c, $id, $notebookId, $pinned, $now, $keywords);
            // Counters last: the notebook row stays locked only until the commit that follows.
            $c->executeStatement('UPDATE notebooks SET note_count = note_count + 1 WHERE id = ?', [$notebookId]);

            return $id;
        });
    }

    /** Locks the note and checks the caller's role. */
    private function lock(Connection $c, int $userId, int $noteId, string $needed): array
    {
        $row = $c->fetchAssociative(
            'SELECT n.id, n.notebook_id, n.title, n.body, n.version, n.pinned, n.updated_at, n.attachment_count,
                    COALESCE(n.editor_id, n.author_id) AS editor_id, m.role
             FROM notes n LEFT JOIN members m ON m.notebook_id = n.notebook_id AND m.user_id = ?
             WHERE n.id = ? FOR UPDATE OF n',
            [$userId, $noteId],
        );
        if (false === $row) {
            throw DomainError::notFound();
        }
        Db::need($row['role'], $needed);

        return $row;
    }

    public function update(int $userId, int $noteId, mixed $title, mixed $body, mixed $version): void
    {
        $this->db->tx(function (Connection $c) use ($userId, $noteId, $title, $body, $version): void {
            $note = $this->lock($c, $userId, $noteId, 'editor');
            if ($version !== $note['version']) {
                throw new DomainError('conflict', 'This note was changed since you opened it: reload it and apply your change again.');
            }
            $title = Text::field($title, 'title', 1, 120);
            $body = Text::field($body, 'text', 0, 20000);
            $this->newVersion($c, $userId, $note, $title, $body);
        });
    }

    public function restore(int $userId, int $noteId, int $version): void
    {
        $this->db->tx(function (Connection $c) use ($userId, $noteId, $version): void {
            $note = $this->lock($c, $userId, $noteId, 'editor');
            if ($version === $note['version']) {
                return;
            }
            $old = $c->fetchAssociative('SELECT title, body FROM note_versions WHERE note_id = ? AND version = ?', [$noteId, $version]);
            if (false === $old) {
                throw DomainError::notFound();
            }
            $this->newVersion($c, $userId, $note, $old['title'], $old['body']);
        });
    }

    private function newVersion(Connection $c, int $userId, array $note, string $title, string $body): void
    {
        if ($title === $note['title'] && $body === $note['body']) {
            return;
        }
        $now = Text::now();
        $c->executeStatement(
            'INSERT INTO note_versions (note_id, version, title, body, author_id, created_at) VALUES (?, ?, ?, ?, ?, ?)',
            [$note['id'], $note['version'], $note['title'], $note['body'], $note['editor_id'], $note['updated_at']],
        );
        $c->executeStatement(
            'UPDATE notes SET title = ?, body = ?, version = version + 1, updated_at = ?, editor_id = ? WHERE id = ?',
            [$title, $body, $now, $userId, $note['id']],
        );
        $c->executeStatement('UPDATE note_keywords SET updated_at = ? WHERE note_id = ?', [$now, $note['id']]);
    }

    /** API PATCH: any of pinned, remind_on, keywords (the whole list). */
    public function patch(int $userId, int $noteId, array $changes): void
    {
        if (!array_intersect_key($changes, ['pinned' => 1, 'remind_on' => 1, 'keywords' => 1])) {
            throw DomainError::invalid('Give pinned, remind_on or keywords.');
        }
        $this->db->tx(function (Connection $c) use ($userId, $noteId, $changes): void {
            $note = $this->lock($c, $userId, $noteId, 'editor');
            $pinned = $note['pinned'];
            if (\array_key_exists('pinned', $changes)) {
                if (!\is_bool($changes['pinned'])) {
                    throw DomainError::invalid('pinned must be true or false.');
                }
                $pinned = $changes['pinned'];
            }
            if (\array_key_exists('remind_on', $changes)) {
                if (null !== $changes['remind_on'] && (!\is_string($changes['remind_on']) || '' === $changes['remind_on'])) {
                    throw DomainError::invalid('The date must be written YYYY-MM-DD.');
                }
                $remind = Text::date($changes['remind_on']);
            }
            $words = \array_key_exists('keywords', $changes) ? Text::keywords($changes['keywords']) : null;

            if ($pinned !== $note['pinned']) {
                $this->setPinned($c, $noteId, $pinned);
            }
            if (\array_key_exists('remind_on', $changes)) {
                $c->executeStatement('UPDATE notes SET remind_on = ? WHERE id = ?', [$remind, $noteId]);
            }
            if (null !== $words) {
                $current = $c->fetchFirstColumn('SELECT word FROM note_keywords WHERE note_id = ?', [$noteId]);
                $removed = array_values(array_diff($current, $words));
                $added = array_values(array_diff($words, $current));
                $this->removeWords($c, $noteId, $note['notebook_id'], $removed);
                $this->addWords($c, $noteId, $note['notebook_id'], $pinned, $note['updated_at'], $added);
            }
        });
    }

    public function setPin(int $userId, int $noteId, bool $pinned): void
    {
        $this->db->tx(function (Connection $c) use ($userId, $noteId, $pinned): void {
            $note = $this->lock($c, $userId, $noteId, 'editor');
            if ($pinned !== $note['pinned']) {
                $this->setPinned($c, $noteId, $pinned);
            }
        });
    }

    private function setPinned(Connection $c, int $noteId, bool $pinned): void
    {
        $c->executeStatement('UPDATE notes SET pinned = ? WHERE id = ?', [Db::bool($pinned), $noteId]);
        $c->executeStatement('UPDATE note_keywords SET pinned = ? WHERE note_id = ?', [Db::bool($pinned), $noteId]);
    }

    public function setReminder(int $userId, int $noteId, mixed $date): void
    {
        $date = Text::date(\is_string($date) ? trim($date) : $date);
        $this->db->tx(function (Connection $c) use ($userId, $noteId, $date): void {
            $this->lock($c, $userId, $noteId, 'editor');
            $c->executeStatement('UPDATE notes SET remind_on = ? WHERE id = ?', [$date, $noteId]);
        });
    }

    public function addKeyword(int $userId, int $noteId, mixed $word): void
    {
        $word = Text::keyword($word);
        $this->db->tx(function (Connection $c) use ($userId, $noteId, $word): void {
            $note = $this->lock($c, $userId, $noteId, 'editor');
            $current = $c->fetchFirstColumn('SELECT word FROM note_keywords WHERE note_id = ?', [$noteId]);
            if (\in_array($word, $current, true)) {
                return;
            }
            if (\count($current) >= 10) {
                throw DomainError::invalid('A note has at most 10 keywords.');
            }
            $this->addWords($c, $noteId, $note['notebook_id'], $note['pinned'], $note['updated_at'], [$word]);
        });
    }

    public function removeKeyword(int $userId, int $noteId, mixed $word): void
    {
        $word = \is_string($word) ? Text::lower($word) : '';
        $this->db->tx(function (Connection $c) use ($userId, $noteId, $word): void {
            $note = $this->lock($c, $userId, $noteId, 'editor');
            $this->removeWords($c, $noteId, $note['notebook_id'], [$word]);
        });
    }

    /** @param list<string> $words */
    private function addWords(Connection $c, int $noteId, int $notebookId, bool $pinned, string $updatedAt, array $words): void
    {
        sort($words, \SORT_STRING); // lock notebook_keywords rows in one order
        foreach ($words as $w) {
            $c->executeStatement(
                'INSERT INTO note_keywords (note_id, word, notebook_id, pinned, updated_at) VALUES (?, ?, ?, ?, ?)',
                [$noteId, $w, $notebookId, Db::bool($pinned), $updatedAt],
            );
            $c->executeStatement(
                'INSERT INTO notebook_keywords (notebook_id, word, count) VALUES (?, ?, 1)
                 ON CONFLICT (notebook_id, word) DO UPDATE SET count = notebook_keywords.count + 1',
                [$notebookId, $w],
            );
        }
    }

    /** @param list<string> $words */
    private function removeWords(Connection $c, int $noteId, int $notebookId, array $words): void
    {
        sort($words, \SORT_STRING);
        foreach ($words as $w) {
            if ($c->executeStatement('DELETE FROM note_keywords WHERE note_id = ? AND word = ?', [$noteId, $w]) > 0) {
                $c->executeStatement('UPDATE notebook_keywords SET count = count - 1 WHERE notebook_id = ? AND word = ?', [$notebookId, $w]);
            }
        }
    }

    public function delete(int $userId, int $noteId): int
    {
        [$notebookId, $files] = $this->db->tx(function (Connection $c) use ($userId, $noteId): array {
            $note = $this->lock($c, $userId, $noteId, 'editor');
            $words = $c->fetchFirstColumn('SELECT word FROM note_keywords WHERE note_id = ? ORDER BY word', [$noteId]);
            $files = $c->fetchFirstColumn('SELECT id FROM attachments WHERE note_id = ?', [$noteId]);
            $c->executeStatement('DELETE FROM notes WHERE id = ?', [$noteId]);
            foreach ($words as $w) {
                $c->executeStatement('UPDATE notebook_keywords SET count = count - 1 WHERE notebook_id = ? AND word = ?', [$note['notebook_id'], $w]);
            }
            $c->executeStatement('UPDATE notebooks SET note_count = note_count - 1 WHERE id = ?', [$note['notebook_id']]);

            return [$note['notebook_id'], $files];
        });
        $this->attachments->unlink($files);

        return $notebookId;
    }

    /** Versions, newest first. The current version is read from notes, older ones from note_versions. */
    public function versions(int $userId, int $noteId, ?string $cursor, int $limit): array
    {
        $this->get($userId, $noteId);
        $after = $this->cursor->decode('versions', $cursor, 1);
        if (null !== $after && !\is_int($after[0])) {
            throw DomainError::invalid('The cursor is not valid.');
        }
        $rows = $this->db->c->fetchAllAssociative(
            'SELECT x.version, x.title, x.body, x.created_at, u.email AS author_email, u.name AS author_name FROM (
                SELECT version, title, body, COALESCE(editor_id, author_id) AS author_id, updated_at AS created_at FROM notes WHERE id = :id
                UNION ALL
                SELECT version, title, body, author_id, created_at FROM note_versions WHERE note_id = :id
             ) x JOIN users u ON u.id = x.author_id WHERE x.version < :after ORDER BY x.version DESC LIMIT :lim',
            ['id' => $noteId, 'after' => $after[0] ?? 2147483647, 'lim' => $limit + 1],
        );

        return $this->page($rows, $limit, 'versions', fn (array $r) => [$r['version']], false);
    }

    public function version(int $userId, int $noteId, int $version): array
    {
        [$note] = $this->get($userId, $noteId);
        if ($version === $note['version']) {
            return ['version' => $version, 'title' => $note['title'], 'body' => $note['body']];
        }
        $row = $this->db->c->fetchAssociative('SELECT version, title, body FROM note_versions WHERE note_id = ? AND version = ?', [$noteId, $version]);
        if (false === $row) {
            throw DomainError::notFound();
        }

        return $row;
    }

    /** @return list<string> search words, lower case */
    public static function searchWords(mixed $q): array
    {
        $q = Text::clean($q, 'search');
        $n = Text::length($q);
        if ($n < 2 || $n > 100) {
            throw DomainError::invalid('Search for 2 to 100 characters.');
        }
        $words = preg_split('/[ \t\n]+/', $q);
        if (\count($words) > 5) {
            throw DomainError::invalid('Search for at most 5 words.');
        }
        foreach ($words as $w) {
            if (Text::length($w) < 2) {
                throw DomainError::invalid('Each searched word needs at least 2 characters.');
            }
        }

        return array_map(Text::lower(...), $words);
    }

    /**
     * One branch per large notebook, with its id written in the SQL, and one branch for all the small ones:
     * PostgreSQL then plans a large notebook with its own statistics (ordered scan that stops early for
     * common words, trigram index for rare words) instead of a generic estimate of ten notes per notebook.
     */
    public function search(int $userId, mixed $q, ?string $cursor, int $limit): array
    {
        $words = self::searchWords($q);
        $after = $this->cursor->decode('search', $cursor, 2);
        if (null !== $after && (!\is_string($after[0]) || !\is_int($after[1]))) {
            throw DomainError::invalid('The cursor is not valid.');
        }
        $notebooks = $this->db->all(
            'SELECT b.id, b.note_count FROM members m JOIN notebooks b ON b.id = m.notebook_id WHERE m.user_id = ? ORDER BY b.id',
            [$userId],
        );
        if (!$notebooks) {
            return ['rows' => [], 'next' => null];
        }
        $p = ['lim' => $limit + 1];
        $where = '';
        foreach ($words as $i => $w) {
            // The trigram index only helps a word with 3 letters or digits in a row; for the others
            // strpos() keeps PostgreSQL from scanning the whole index.
            if (preg_match('/[\p{L}\p{N}]{3}/u', $w)) {
                $where .= " AND lower(title || E'\\n' || body) LIKE :w$i";
                $p["w$i"] = '%'.addcslashes($w, '\\%_').'%';
            } else {
                $where .= " AND strpos(lower(title || E'\\n' || body), :w$i) > 0";
                $p["w$i"] = $w;
            }
        }
        if (null !== $after) {
            $where .= ' AND (updated_at, id) < (CAST(:u AS timestamptz), CAST(:i AS bigint))';
            $p += ['u' => $after[0], 'i' => $after[1]];
        }
        $branches = [];
        $small = [];
        foreach ($notebooks as $nb) {
            if ($nb['note_count'] >= 2000) {
                $branches[] = '(SELECT id, updated_at FROM notes WHERE notebook_id = '.(int) $nb['id'].$where.' ORDER BY updated_at DESC, id DESC LIMIT :lim)';
            } else {
                $small[] = (int) $nb['id'];
            }
        }
        if ($small) {
            $branches[] = "(SELECT id, updated_at FROM notes WHERE notebook_id = ANY(CAST('".Db::ids($small)."' AS bigint[]))".$where.' ORDER BY updated_at DESC, id DESC LIMIT :lim)';
        }
        $sql = 'SELECT '.self::COLS.' FROM ('.implode(' UNION ALL ', $branches).') x
            JOIN notes n ON n.id = x.id JOIN users u ON u.id = n.author_id
            ORDER BY x.updated_at DESC, x.id DESC LIMIT :lim';

        return $this->page($this->db->c->fetchAllAssociative($sql, $p), $limit, 'search',
            fn (array $r) => [$r['updated_at'], $r['id']]);
    }

    /** Per notebook, the first rows of the reminder index; then merged. */
    public function reminders(int $userId, ?string $cursor, int $limit): array
    {
        $after = $this->cursor->decode('reminders', $cursor, 2);
        $p = ['me' => $userId, 'lim' => $limit + 1];
        $cond = '';
        if (null !== $after) {
            if (!\is_string($after[0]) || !\is_int($after[1])) {
                throw DomainError::invalid('The cursor is not valid.');
            }
            $cond = ' AND (r.remind_on, r.id) > (CAST(:d AS date), CAST(:i AS bigint))';
            $p += ['d' => $after[0], 'i' => $after[1]];
        }
        $sql = 'SELECT '.self::COLS.' FROM members m
            CROSS JOIN LATERAL (SELECT r.id, r.remind_on FROM notes r WHERE r.notebook_id = m.notebook_id AND r.remind_on IS NOT NULL'.$cond.'
                                ORDER BY r.remind_on, r.id LIMIT :lim) x
            JOIN notes n ON n.id = x.id JOIN users u ON u.id = n.author_id
            WHERE m.user_id = :me ORDER BY x.remind_on, x.id LIMIT :lim';

        return $this->page($this->db->c->fetchAllAssociative($sql, $p), $limit, 'reminders',
            fn (array $r) => [$r['remind_on'], $r['id']]);
    }

    /** Cuts the extra row, adds keywords, builds the next cursor. */
    private function page(array $rows, int $limit, string $kind, callable $key, bool $keywords = true): array
    {
        $next = null;
        if (\count($rows) > $limit) {
            array_pop($rows);
            $next = $this->cursor->encode($kind, $key($rows[\count($rows) - 1]));
        }
        if ($keywords && $rows) {
            $byNote = [];
            foreach ($this->db->all(
                'SELECT note_id, word FROM note_keywords WHERE note_id = ANY(CAST(? AS bigint[])) ORDER BY word',
                [Db::ids(array_column($rows, 'id'))],
            ) as $k) {
                $byNote[$k['note_id']][] = $k['word'];
            }
            foreach ($rows as &$r) {
                $r['keywords'] = $byNote[$r['id']] ?? [];
            }
        }

        return ['rows' => $rows, 'next' => $next];
    }

    private function withKeywords(array &$note): void
    {
        $note['keywords'] = $this->db->column('SELECT word FROM note_keywords WHERE note_id = ? ORDER BY word', [$note['id']]);
    }
}
