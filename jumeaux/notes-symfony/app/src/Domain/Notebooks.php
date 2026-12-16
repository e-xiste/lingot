<?php

namespace App\Domain;

use Doctrine\DBAL\Connection;

/** Notebooks and their members. */
final class Notebooks
{
    private const COLS = 'b.id, b.name, b.created_at, b.note_count, m.role';

    public function __construct(private readonly Db $db, private readonly Attachments $attachments)
    {
    }

    /** My notebooks, by name (code point order) then id. */
    public function mine(int $userId): array
    {
        return $this->db->c->fetchAllAssociative(
            'SELECT '.self::COLS.' FROM members m JOIN notebooks b ON b.id = m.notebook_id
             WHERE m.user_id = ? ORDER BY b.name, b.id',
            [$userId],
        );
    }

    public function get(int $userId, int $id): array
    {
        $row = $this->db->c->fetchAssociative(
            'SELECT '.self::COLS.' FROM notebooks b JOIN members m ON m.notebook_id = b.id AND m.user_id = ? WHERE b.id = ?',
            [$userId, $id],
        );
        if (false === $row) {
            throw DomainError::notFound();
        }

        return $row;
    }

    public function create(int $userId, mixed $name): int
    {
        $name = Text::field($name, 'name', 1, 80);

        return $this->db->tx(function (Connection $c) use ($userId, $name): int {
            $id = (int) $c->fetchOne('INSERT INTO notebooks (name, created_at) VALUES (?, ?) RETURNING id', [$name, Text::now()]);
            $c->executeStatement("INSERT INTO members (notebook_id, user_id, role) VALUES (?, ?, 'owner')", [$id, $userId]);

            return $id;
        });
    }

    public function rename(int $userId, int $id, mixed $name): void
    {
        $this->db->role($userId, $id, 'owner');
        $name = Text::field($name, 'name', 1, 80);
        $this->db->c->executeStatement('UPDATE notebooks SET name = ? WHERE id = ?', [$name, $id]);
    }

    public function delete(int $userId, int $id): void
    {
        $files = $this->db->tx(function (Connection $c) use ($userId, $id): array {
            $role = $c->fetchOne('SELECT m.role FROM notebooks b JOIN members m ON m.notebook_id = b.id AND m.user_id = ? WHERE b.id = ? FOR UPDATE OF b', [$userId, $id]);
            Db::need(false === $role ? null : $role, 'owner');
            $files = $c->fetchFirstColumn('SELECT a.id FROM attachments a JOIN notes n ON n.id = a.note_id WHERE n.notebook_id = ?', [$id]);
            $c->executeStatement('DELETE FROM notebooks WHERE id = ?', [$id]);

            return $files;
        });
        $this->attachments->unlink($files);
    }

    /** Members, owner first then by email. */
    public function members(int $userId, int $id): array
    {
        $this->db->role($userId, $id);

        return $this->db->c->fetchAllAssociative(
            "SELECT m.user_id, u.email, u.name, m.role FROM members m JOIN users u ON u.id = m.user_id
             WHERE m.notebook_id = ? ORDER BY m.role = 'owner' DESC, u.email, u.id",
            [$id],
        );
    }

    public function member(int $notebookId, int $userId): array
    {
        $row = $this->db->c->fetchAssociative(
            'SELECT m.user_id, u.email, u.name, m.role FROM members m JOIN users u ON u.id = m.user_id WHERE m.notebook_id = ? AND m.user_id = ?',
            [$notebookId, $userId],
        );
        if (false === $row) {
            throw DomainError::notFound();
        }

        return $row;
    }

    private static function invitedRole(mixed $role): string
    {
        if ('editor' !== $role && 'reader' !== $role) {
            throw DomainError::invalid('The role must be editor or reader.');
        }

        return $role;
    }

    public function invite(int $userId, int $id, mixed $email, mixed $role): int
    {
        $this->db->role($userId, $id, 'owner');
        $role = self::invitedRole($role);
        $email = Accounts::email($email);
        $target = $this->db->c->fetchOne('SELECT id FROM users WHERE email = ?', [$email]);
        if (false === $target) {
            throw DomainError::invalid('No account uses this email address.');
        }
        $done = $this->db->c->executeStatement(
            'INSERT INTO members (notebook_id, user_id, role) VALUES (?, ?, ?) ON CONFLICT DO NOTHING',
            [$id, $target, $role],
        );
        if (0 === $done) {
            throw DomainError::invalid('This account is already a member.');
        }

        return (int) $target;
    }

    public function changeRole(int $userId, int $id, int $target, mixed $role): void
    {
        $this->db->role($userId, $id, 'owner');
        $current = $this->db->c->fetchOne('SELECT role FROM members WHERE notebook_id = ? AND user_id = ?', [$id, $target]);
        if (false === $current) {
            throw DomainError::notFound();
        }
        $role = self::invitedRole($role);
        if ('owner' === $current) {
            throw DomainError::invalid('The owner keeps the owner role; transfer the ownership instead.');
        }
        $this->db->c->executeStatement("UPDATE members SET role = ? WHERE notebook_id = ? AND user_id = ? AND role <> 'owner'", [$role, $id, $target]);
    }

    /** Removes a member (owner) or leaves the notebook (target = caller). */
    public function remove(int $userId, int $id, int $target): void
    {
        $role = $this->db->role($userId, $id);
        if ($target === $userId) {
            if ('owner' === $role) {
                throw DomainError::invalid('The owner cannot leave the notebook; transfer the ownership first.');
            }
        } else {
            Db::need($role, 'owner');
            $current = $this->db->c->fetchOne('SELECT role FROM members WHERE notebook_id = ? AND user_id = ?', [$id, $target]);
            if (false === $current) {
                throw DomainError::notFound();
            }
        }
        $this->db->c->executeStatement("DELETE FROM members WHERE notebook_id = ? AND user_id = ? AND role <> 'owner'", [$id, $target]);
    }

    public function transfer(int $userId, int $id, mixed $target): void
    {
        $this->db->tx(function (Connection $c) use ($userId, $id, $target): void {
            $role = $c->fetchOne('SELECT m.role FROM notebooks b JOIN members m ON m.notebook_id = b.id AND m.user_id = ? WHERE b.id = ? FOR UPDATE OF b', [$userId, $id]);
            Db::need(false === $role ? null : $role, 'owner');
            if (!\is_int($target) || $target === $userId) {
                throw DomainError::invalid('Choose another member as the new owner.');
            }
            $done = $c->executeStatement("UPDATE members SET role = 'owner' WHERE notebook_id = ? AND user_id = ?", [$id, $target]);
            if (0 === $done) {
                throw DomainError::invalid('The new owner must be a member of the notebook.');
            }
            $c->executeStatement("UPDATE members SET role = 'editor' WHERE notebook_id = ? AND user_id = ?", [$id, $userId]);
        });
    }
}
