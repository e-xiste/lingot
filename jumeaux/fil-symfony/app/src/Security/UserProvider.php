<?php

namespace App\Security;

use Doctrine\DBAL\Connection;
use Symfony\Component\Security\Core\Exception\UserNotFoundException;
use Symfony\Component\Security\Core\User\PasswordAuthenticatedUserInterface;
use Symfony\Component\Security\Core\User\PasswordUpgraderInterface;
use Symfony\Component\Security\Core\User\UserInterface;
use Symfony\Component\Security\Core\User\UserProviderInterface;

/**
 * The login form gives an e-mail address; the session keeps the user as is,
 * since a handle and a name never change (spec section 5: no profile edit).
 */
final class UserProvider implements UserProviderInterface, PasswordUpgraderInterface
{
    public function __construct(private readonly Connection $db)
    {
    }

    public function loadUserByIdentifier(string $identifier): UserInterface
    {
        $row = $this->db->fetchAssociative(
            'SELECT id, handle, name, password FROM users WHERE email_lc = ?',
            [mb_strtolower($identifier)],
        );
        if (false === $row) {
            throw new UserNotFoundException();
        }

        return new User((int) $row['id'], $row['handle'], $row['name'], $row['password']);
    }

    public function refreshUser(UserInterface $user): UserInterface
    {
        return $user;
    }

    public function supportsClass(string $class): bool
    {
        return User::class === $class;
    }

    /** Imported accounts carry a cheap hash; the first login rehashes it at the production cost. */
    public function upgradePassword(PasswordAuthenticatedUserInterface $user, string $newHashedPassword): void
    {
        \assert($user instanceof User);
        $this->db->executeStatement('UPDATE users SET password = ? WHERE id = ?', [$newHashedPassword, $user->id]);
    }
}
