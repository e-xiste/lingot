<?php

namespace App\Security;

use Doctrine\DBAL\Connection;
use Symfony\Component\Security\Core\Exception\BadCredentialsException;
use Symfony\Component\Security\Http\AccessToken\AccessTokenHandlerInterface;
use Symfony\Component\Security\Http\Authenticator\Passport\Badge\UserBadge;

final class ApiTokenHandler implements AccessTokenHandlerInterface
{
    public function __construct(private readonly Connection $db)
    {
    }

    public function getUserBadgeFrom(#[\SensitiveParameter] string $accessToken): UserBadge
    {
        $row = $this->db->fetchAssociative(
            'SELECT u.id, u.handle, u.name FROM api_tokens t JOIN users u ON u.id = t.user_id WHERE t.token_hash = ?',
            [hash('sha256', $accessToken, true)],
            [\Doctrine\DBAL\ParameterType::BINARY],
        );
        if (false === $row) {
            throw new BadCredentialsException('Invalid token.');
        }
        $user = new User((int) $row['id'], $row['handle'], $row['name']);

        return new UserBadge($user->getUserIdentifier(), static fn () => $user);
    }
}
