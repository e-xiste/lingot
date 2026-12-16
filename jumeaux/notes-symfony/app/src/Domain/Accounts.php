<?php

namespace App\Domain;

use Symfony\Component\PasswordHasher\Hasher\NativePasswordHasher;

/** Accounts, sessions and API tokens. */
final class Accounts
{
    private NativePasswordHasher $hasher;

    public function __construct(private readonly Db $db)
    {
        // Symfony's production default (bcrypt, cost 13).
        $this->hasher = new NativePasswordHasher();
    }

    public static function email(mixed $value): string
    {
        $email = Text::lower(Text::clean($value, 'email'));
        if (!preg_match('/^[^\s@]+@[^\s@]+$/u', $email)) {
            throw DomainError::invalid('Enter an email address like name@example.com.');
        }

        return $email;
    }

    public function signup(mixed $email, mixed $password, mixed $name): int
    {
        $email = self::email($email);
        if (!\is_string($password) || !mb_check_encoding($password, 'UTF-8') || mb_strlen($password) < 8) {
            throw DomainError::invalid('The password must have at least 8 characters.');
        }
        if (\strlen($password) > 4096) {
            throw DomainError::invalid('The password is too long.');
        }
        $name = Text::field($name, 'name', 1, 50);
        $id = $this->db->c->fetchOne(
            'INSERT INTO users (email, password_hash, name) VALUES (?, ?, ?) ON CONFLICT (email) DO NOTHING RETURNING id',
            [$email, $this->hasher->hash($password), $name],
        );
        if (false === $id) {
            throw DomainError::invalid('An account already uses this email address.');
        }

        return (int) $id;
    }

    public function login(mixed $email, mixed $password): int
    {
        $refused = DomainError::invalid('Wrong email or password.');
        if (!\is_string($email) || !\is_string($password) || \strlen($password) > 4096) {
            throw $refused;
        }
        try {
            $email = self::email($email);
        } catch (DomainError) {
            throw $refused;
        }
        $row = $this->db->c->fetchAssociative('SELECT id, password_hash FROM users WHERE email = ?', [$email]);
        if (false === $row || !$this->hasher->verify($row['password_hash'], $password)) {
            throw $refused;
        }
        // Imported accounts carry a cheap hash (see LIVRAISON.md): upgrade it at the first login.
        if ($this->hasher->needsRehash($row['password_hash'])) {
            $this->db->c->executeStatement('UPDATE users SET password_hash = ? WHERE id = ?', [$this->hasher->hash($password), $row['id']]);
        }

        return (int) $row['id'];
    }

    public function openSession(int $userId): string
    {
        $token = self::token();
        $this->db->c->executeStatement(
            'INSERT INTO sessions (token_hash, user_id, csrf) VALUES (?, ?, ?)',
            [hash('sha256', $token), $userId, self::token()],
        );

        return $token;
    }

    public function closeSession(string $token): void
    {
        $this->db->c->executeStatement('DELETE FROM sessions WHERE token_hash = ?', [hash('sha256', $token)]);
    }

    public function sessionUser(string $token): ?User
    {
        if (\strlen($token) > 100) {
            return null;
        }
        $row = $this->db->c->fetchAssociative(
            'SELECT u.id, u.email, u.name, s.csrf FROM sessions s JOIN users u ON u.id = s.user_id WHERE s.token_hash = ?',
            [hash('sha256', $token)],
        );

        return false === $row ? null : new User($row['id'], $row['email'], $row['name'], $row['csrf']);
    }

    public function createApiToken(int $userId): string
    {
        $token = self::token();
        $this->db->c->executeStatement('INSERT INTO api_tokens (token_hash, user_id) VALUES (?, ?)', [hash('sha256', $token), $userId]);

        return $token;
    }

    public function apiUser(string $token): ?User
    {
        if (\strlen($token) > 100) {
            return null;
        }
        $row = $this->db->c->fetchAssociative(
            'SELECT u.id, u.email, u.name FROM api_tokens t JOIN users u ON u.id = t.user_id WHERE t.token_hash = ?',
            [hash('sha256', $token)],
        );

        return false === $row ? null : new User($row['id'], $row['email'], $row['name']);
    }

    private static function token(): string
    {
        return rtrim(strtr(base64_encode(random_bytes(32)), '+/', '-_'), '=');
    }
}
