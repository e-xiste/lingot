<?php

namespace App\Security;

use Symfony\Component\Security\Core\User\PasswordAuthenticatedUserInterface;
use Symfony\Component\Security\Core\User\UserInterface;

final class User implements UserInterface, PasswordAuthenticatedUserInterface
{
    public function __construct(
        public readonly int $id,
        public readonly string $handle,
        public readonly string $name,
        private ?string $password = null,
    ) {
    }

    public function getRoles(): array
    {
        return ['ROLE_USER'];
    }

    public function getUserIdentifier(): string
    {
        return (string) $this->id;
    }

    public function getPassword(): ?string
    {
        return $this->password;
    }

    // The hash never goes to the session.
    public function __serialize(): array
    {
        return ['i' => $this->id, 'h' => $this->handle, 'n' => $this->name];
    }

    public function __unserialize(array $data): void
    {
        $this->id = $data['i'];
        $this->handle = $data['h'];
        $this->name = $data['n'];
        $this->password = null;
    }
}
