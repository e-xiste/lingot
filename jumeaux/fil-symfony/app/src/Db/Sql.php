<?php

namespace App\Db;

use Doctrine\DBAL\Connection;

/**
 * Prepared statements kept for the life of the worker: PostgreSQL parses and
 * plans each query once per connection instead of once per request (the
 * planning of the page queries cost more than their execution). Parameters
 * are always bound, never put in the SQL text.
 */
final class Sql
{
    private ?\PDO $pdo = null;
    /** @var array<string, \PDOStatement> */
    private array $statements = [];

    public function __construct(private readonly Connection $connection)
    {
    }

    private function run(string $sql, array $params): \PDOStatement
    {
        $pdo = $this->connection->getNativeConnection();
        if ($pdo !== $this->pdo) {
            $this->pdo = $pdo;
            $this->statements = [];
        }
        $statement = $this->statements[$sql] ??= $pdo->prepare($sql);
        $statement->execute($params);

        return $statement;
    }

    /** @return list<array<string, mixed>> */
    public function all(string $sql, array $params = []): array
    {
        return $this->run($sql, $params)->fetchAll(\PDO::FETCH_ASSOC);
    }

    /** @return array<string, mixed>|null */
    public function row(string $sql, array $params = []): ?array
    {
        $statement = $this->run($sql, $params);
        $row = $statement->fetch(\PDO::FETCH_ASSOC);
        $statement->closeCursor();

        return false === $row ? null : $row;
    }

    /** First column of the first row, or false when there is no row. */
    public function one(string $sql, array $params = []): mixed
    {
        $statement = $this->run($sql, $params);
        $value = $statement->fetchColumn();
        $statement->closeCursor();

        return $value;
    }

    /** @return int number of rows changed */
    public function exec(string $sql, array $params = []): int
    {
        return $this->run($sql, $params)->rowCount();
    }

    /**
     * @template T
     * @param callable(): T $fn
     * @return T
     */
    public function transaction(callable $fn): mixed
    {
        return $this->connection->transactional($fn);
    }
}
