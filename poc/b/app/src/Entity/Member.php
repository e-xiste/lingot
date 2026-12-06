<?php

namespace App\Entity;

use Doctrine\ORM\Mapping as ORM;

#[ORM\Entity]
#[ORM\Table(name: 'members')]
class Member
{
    public const OWNER = 'owner';
    public const WRITE = 'write';
    public const READ = 'read';

    #[ORM\Id]
    #[ORM\GeneratedValue(strategy: 'IDENTITY')]
    #[ORM\Column(type: 'bigint')]
    private ?int $id = null;

    public function __construct(
        #[ORM\ManyToOne(targetEntity: TodoList::class)]
        #[ORM\JoinColumn(name: 'list_id', nullable: false, onDelete: 'CASCADE')]
        private TodoList $list,
        #[ORM\ManyToOne(targetEntity: User::class)]
        #[ORM\JoinColumn(name: 'user_id', nullable: false, onDelete: 'CASCADE')]
        private User $user,
        #[ORM\Column(type: 'text')]
        private string $role,
    ) {
    }

    public function getId(): int
    {
        return (int) $this->id;
    }

    public function getRole(): string
    {
        return $this->role;
    }
}
