<?php

namespace App\Service;

use Doctrine\DBAL\ArrayParameterType;
use Doctrine\DBAL\Connection;
use Doctrine\DBAL\ParameterType;

/**
 * Read-side SQL. Pages that read many rows use plain SQL (parameterized) instead of
 * hydrating entities. Every method that touches a list takes the current user id and
 * checks membership in the same query.
 */
final class TodoQueries
{
    public const PAGE_SIZE = 50;
    public const TODAY_LIMIT = 200;

    public function __construct(private readonly Connection $db)
    {
    }

    public static function today(): string
    {
        return gmdate('Y-m-d');
    }

    /**
     * @return array{id: int, name: string, role: ?string}|null null when the list does not exist
     */
    public function listWithRole(int $listId, int $userId): ?array
    {
        $row = $this->db->fetchAssociative(
            'SELECT l.id, l.name, m.role FROM lists l LEFT JOIN members m ON m.list_id = l.id AND m.user_id = ? WHERE l.id = ?',
            [$userId, $listId],
            [ParameterType::INTEGER, ParameterType::INTEGER],
        );
        if (false === $row) {
            return null;
        }

        return ['id' => (int) $row['id'], 'name' => $row['name'], 'role' => $row['role']];
    }

    /**
     * @return array<string, mixed>|null the task with list_name and role (role null without access)
     */
    public function taskWithRole(int $taskId, int $userId): ?array
    {
        $row = $this->db->fetchAssociative(
            'SELECT t.id, t.list_id, t.title, t.done, t.due, t.priority, l.name AS list_name, m.role
               FROM tasks t
               JOIN lists l ON l.id = t.list_id
               LEFT JOIN members m ON m.list_id = t.list_id AND m.user_id = ?
              WHERE t.id = ?',
            [$userId, $taskId],
            [ParameterType::INTEGER, ParameterType::INTEGER],
        );
        if (false === $row) {
            return null;
        }
        $row['id'] = (int) $row['id'];
        $row['list_id'] = (int) $row['list_id'];
        $row['done'] = (bool) $row['done'];

        return $row;
    }

    /**
     * One row per accessible list, sorted by name, with open / late / done counters.
     *
     * @return list<array{id: int, name: string, role: string, open: int, late: int, done: int}>
     */
    public function dashboard(int $userId): array
    {
        $rows = $this->db->fetchAllAssociative(
            'SELECT l.id, l.name, m.role,
                    coalesce(sum(s.n) FILTER (WHERE NOT s.done), 0) AS open,
                    coalesce(sum(s.n) FILTER (WHERE NOT s.done AND s.due < CAST(? AS date)), 0) AS late,
                    coalesce(sum(s.n) FILTER (WHERE s.done), 0) AS done
               FROM members m
               JOIN lists l ON l.id = m.list_id
               LEFT JOIN list_stats s ON s.list_id = l.id
              WHERE m.user_id = ?
              GROUP BY l.id, l.name, m.role
              ORDER BY l.name, l.id',
            [self::today(), $userId],
            [ParameterType::STRING, ParameterType::INTEGER],
        );

        return array_map(static fn (array $r) => [
            'id' => (int) $r['id'], 'name' => $r['name'], 'role' => $r['role'],
            'open' => (int) $r['open'], 'late' => (int) $r['late'], 'done' => (int) $r['done'],
        ], $rows);
    }

    /**
     * @return list<array{id: int, name: string, role: string}>
     */
    public function accessibleLists(int $userId): array
    {
        $rows = $this->db->fetchAllAssociative(
            'SELECT l.id, l.name, m.role FROM members m JOIN lists l ON l.id = m.list_id WHERE m.user_id = ? ORDER BY l.name, l.id',
            [$userId],
            [ParameterType::INTEGER],
        );

        return array_map(static fn (array $r) => ['id' => (int) $r['id'], 'name' => $r['name'], 'role' => $r['role']], $rows);
    }

    /**
     * One page of tasks of a list, sorted by due date (no due date last), then id.
     * Keyset pagination: the cursor is the (due, id) of the last row of the previous page.
     *
     * @return array{rows: list<array<string, mixed>>, next: ?array{due: ?string, id: int}}
     */
    public function listTasks(int $listId, ?bool $done, ?int $tagId, ?TaskCursor $cursor): array
    {
        $limit = self::PAGE_SIZE + 1;
        $where = 't.list_id = :list';
        $params = ['list' => $listId, 'limit' => $limit];
        $types = ['list' => ParameterType::INTEGER, 'limit' => ParameterType::INTEGER];
        if (null !== $done) {
            $where .= ' AND t.done = :done';
            $params['done'] = $done;
            $types['done'] = ParameterType::BOOLEAN;
        }
        if (null !== $tagId) {
            $where .= ' AND EXISTS (SELECT 1 FROM task_tags tt WHERE tt.task_id = t.id AND tt.tag_id = :tag)';
            $params['tag'] = $tagId;
            $types['tag'] = ParameterType::INTEGER;
        }

        $cols = 't.id, t.title, t.done, t.due, t.priority';
        // Rows with a due date, then rows without: two index range scans, each limited.
        $withDue = "SELECT $cols FROM tasks t WHERE $where AND t.due IS NOT NULL";
        $noDue = "SELECT $cols FROM tasks t WHERE $where AND t.due IS NULL";
        if (null === $cursor) {
            $sql = "($withDue ORDER BY t.due, t.id LIMIT :limit) UNION ALL ($noDue ORDER BY t.id LIMIT :limit)";
        } elseif (null !== $cursor->due) {
            $params['cdue'] = $cursor->due;
            $params['cid'] = $cursor->id;
            $types['cdue'] = ParameterType::STRING;
            $types['cid'] = ParameterType::INTEGER;
            $sql = "($withDue AND (t.due, t.id) > (CAST(:cdue AS date), :cid) ORDER BY t.due, t.id LIMIT :limit) UNION ALL ($noDue ORDER BY t.id LIMIT :limit)";
        } else {
            $params['cid'] = $cursor->id;
            $types['cid'] = ParameterType::INTEGER;
            $sql = "$noDue AND t.id > :cid ORDER BY t.id LIMIT :limit";
        }
        $sql = "SELECT * FROM ($sql) p ORDER BY p.due NULLS LAST, p.id LIMIT :limit";

        $rows = $this->db->fetchAllAssociative($sql, $params, $types);
        $next = null;
        if (\count($rows) > self::PAGE_SIZE) {
            array_pop($rows);
            $last = $rows[\count($rows) - 1];
            $next = new TaskCursor($last['due'], (int) $last['id']);
        }

        $ids = [];
        foreach ($rows as &$r) {
            $r['id'] = (int) $r['id'];
            $r['done'] = (bool) $r['done'];
            $r['tags'] = [];
            $ids[] = $r['id'];
        }
        unset($r);

        if ($ids) {
            $tags = $this->tagsForTasks($ids);
            foreach ($rows as &$r) {
                $r['tags'] = $tags[$r['id']] ?? [];
            }
            unset($r);
        }

        return ['rows' => $rows, 'next' => $next];
    }

    /**
     * @param list<int> $taskIds
     *
     * @return array<int, list<array{id: int, name: string}>>
     */
    public function tagsForTasks(array $taskIds): array
    {
        $out = [];
        $rows = $this->db->fetchAllAssociative(
            'SELECT tt.task_id, g.id, g.name FROM task_tags tt JOIN tags g ON g.id = tt.tag_id WHERE tt.task_id IN (?) ORDER BY g.name, g.id',
            [$taskIds],
            [ArrayParameterType::INTEGER],
        );
        foreach ($rows as $r) {
            $out[(int) $r['task_id']][] = ['id' => (int) $r['id'], 'name' => $r['name']];
        }

        return $out;
    }

    /**
     * @return list<array{id: int, name: string}>
     */
    public function listTags(int $listId): array
    {
        $rows = $this->db->fetchAllAssociative(
            'SELECT id, name FROM tags WHERE list_id = ? ORDER BY name, id',
            [$listId],
            [ParameterType::INTEGER],
        );

        return array_map(static fn (array $r) => ['id' => (int) $r['id'], 'name' => $r['name']], $rows);
    }

    /**
     * Open tasks due today or earlier (UTC), across accessible lists.
     *
     * @return list<array<string, mixed>>
     */
    public function todayTasks(int $userId): array
    {
        return $this->db->fetchAllAssociative(
            // One bounded index scan per accessible list, then a merge of at most 200 rows each.
            'SELECT t.id, t.title, t.due, t.list_id, l.name AS list_name
               FROM members m
               CROSS JOIN LATERAL (
                   SELECT t.id, t.title, t.due, t.list_id FROM tasks t
                    WHERE t.list_id = m.list_id AND t.done = false AND t.due <= CAST(:today AS date)
                    ORDER BY t.due, t.id LIMIT '.self::TODAY_LIMIT.'
               ) t
               JOIN lists l ON l.id = m.list_id
              WHERE m.user_id = :user
              ORDER BY t.due, t.id
              LIMIT '.self::TODAY_LIMIT,
            ['today' => self::today(), 'user' => $userId],
            ['today' => ParameterType::STRING, 'user' => ParameterType::INTEGER],
        );
    }

    /**
     * @return list<array{user_id: int, email: string, role: string}>
     */
    public function members(int $listId): array
    {
        $rows = $this->db->fetchAllAssociative(
            "SELECT u.id AS user_id, u.email, m.role
               FROM members m JOIN users u ON u.id = m.user_id
              WHERE m.list_id = ?
              ORDER BY (m.role <> 'owner'), u.email",
            [$listId],
            [ParameterType::INTEGER],
        );

        return array_map(static fn (array $r) => ['user_id' => (int) $r['user_id'], 'email' => $r['email'], 'role' => $r['role']], $rows);
    }
}
