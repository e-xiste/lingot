<?php

namespace App\Domain;

use Doctrine\DBAL\Connection;
use Doctrine\DBAL\Exception\RetryableException;

/** Database access shared by the stores: transactions with retry, membership checks. */
final class Db
{
    public const RANK = ['reader' => 1, 'editor' => 2, 'owner' => 3];

    public function __construct(public readonly Connection $c)
    {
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
        $role = $this->c->fetchOne('SELECT role FROM members WHERE notebook_id = ? AND user_id = ?', [$notebookId, $userId]);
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
