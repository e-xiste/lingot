<?php

namespace App\Entity;

use Doctrine\ORM\Mapping as ORM;

/**
 * An API token. Only the SHA-256 of the token is stored; the token itself is shown once.
 */
#[ORM\Entity]
#[ORM\Table(name: 'api_tokens')]
class ApiToken
{
    #[ORM\Id]
    #[ORM\GeneratedValue(strategy: 'IDENTITY')]
    #[ORM\Column(type: 'bigint')]
    private ?int $id = null;

    #[ORM\Column(type: 'datetimetz_immutable', nullable: true)]
    private ?\DateTimeImmutable $createdAt;

    public function __construct(
        #[ORM\ManyToOne(targetEntity: User::class)]
        #[ORM\JoinColumn(name: 'user_id', nullable: false, onDelete: 'CASCADE')]
        private User $user,
        #[ORM\Column(type: 'text')]
        private string $tokenHash,
    ) {
        $this->createdAt = new \DateTimeImmutable();
    }

    public static function hash(string $token): string
    {
        return hash('sha256', $token);
    }
}
