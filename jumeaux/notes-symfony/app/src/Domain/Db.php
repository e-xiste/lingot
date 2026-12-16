<?php

namespace App\Domain;

use Doctrine\DBAL\Connection;
use Doctrine\DBAL\Exception\RetryableException;

/** Database access shared by the stores: transactions with retry, membership checks. */
final class Db
{
    public const RANK = ['reader' => 1, 'editor' => 2, 'owner' => 3];

    /** @var array<string, \PDOStatement> */
    private array $statements = [];

    public function __construct(public readonly Connection $c)
    {
    }

    /**
     * Read queries of the hot paths go through server-side prepared statements kept for the life of the
     * worker, so PostgreSQL parses and plans them once instead of at every request.
     */
    public function all(string $sql, array $params = []): array
    {
        return $this->run($sql, $params)->fetchAll(\PDO::FETCH_ASSOC);
    }

    public function row(string $sql, array $params = []): array|false
    {
        $st = $this->run($sql, $params);
        $row = $st->fetch(\PDO::FETCH_ASSOC);
        $st->closeCursor();

        return $row;
    }

    public function one(string $sql, array $params = []): mixed
    {
        $st = $this->run($sql, $params);
        $v = $st->fetchColumn();
        $st->closeCursor();

        return $v;
    }

    public function column(string $sql, array $params = []): array
    {
        return $this->run($sql, $params)->fetchAll(\PDO::FETCH_COLUMN);
    }

    private function run(string $sql, array $params): \PDOStatement
    {
        $st = $this->statements[$sql] ??= $this->c->getNativeConnection()->prepare($sql, [\Pdo\Pgsql::ATTR_DISABLE_PREPARES => false]);
        $st->execute($params);

        return $st;
    }

    /** A PostgreSQL array literal of integers, for "= ANY(CAST(? AS bigint[]))". */
    public static function ids(array $ids): string
    {
        return '{'.implode(',', array_map('intval', $ids)).'}';
    }

    /**
     * Runs $fn in a transaction, again when PostgreSQL reports a deadlock or a serialization failure.
     *
     * @template T
     *
     * @param callable(Connection): T $fn
     *
     * @return T
     */
    public function tx(callable $fn): mixed
    {
        for ($attempt = 1; ; ++$attempt) {
            try {
                return $this->c->transactional($fn);
            } catch (RetryableException $e) {
                if ($attempt >= 5) {
                    throw $e;
                }
                usleep(random_int(1000, 10000) * $attempt);
            }
        }
    }

    /** Role of the user in the notebook; not_found if not a member, forbidden if the role is too low. */
    public function role(int $userId, int $notebookId, string $needed = 'reader'): string
    {
        $role = $this->one('SELECT role FROM members WHERE notebook_id = ? AND user_id = ?', [$notebookId, $userId]);
        if (false === $role) {
            throw DomainError::notFound();
        }
        self::need($role, $needed);

        return $role;
    }

    public static function need(?string $role, string $needed): void
    {
        if (null === $role) {
            throw DomainError::notFound();
        }
        if (self::RANK[$role] < self::RANK[$needed]) {
            throw DomainError::forbidden();
        }
    }

    public static function bool(bool $b): string
    {
        return $b ? 'true' : 'false';
    }

    /** limit parameter of the API lists: 1 to 100, 20 by default. */
    public static function limit(?string $raw, int $default): int
    {
        if (null === $raw) {
            return $default;
        }
        if (!preg_match('/^\d{1,3}$/', $raw) || (int) $raw < 1 || (int) $raw > 100) {
            throw DomainError::invalid('limit must be an integer from 1 to 100.');
        }

        return (int) $raw;
    }
}
