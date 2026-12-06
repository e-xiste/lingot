<?php

namespace App\Entity;

use Doctrine\ORM\Mapping as ORM;

#[ORM\Entity]
#[ORM\Table(name: 'tasks')]
class Task
{
    public const PRIORITIES = ['low', 'normal', 'high'];

    #[ORM\Id]
    #[ORM\GeneratedValue(strategy: 'IDENTITY')]
    #[ORM\Column(type: 'bigint')]
    private ?int $id = null;

    #[ORM\Column(type: 'boolean')]
    private bool $done = false;

    #[ORM\Column(type: 'datetimetz_immutable', nullable: true)]
    private ?\DateTimeImmutable $createdAt;

    public function __construct(
        #[ORM\ManyToOne(targetEntity: TodoList::class)]
        #[ORM\JoinColumn(name: 'list_id', nullable: false, onDelete: 'CASCADE')]
        private TodoList $list,
        #[ORM\Column(type: 'text')]
        private string $title,
        #[ORM\Column(type: 'date_immutable', nullable: true)]
        private ?\DateTimeImmutable $due,
        #[ORM\Column(type: 'text')]
        private string $priority,
    ) {
        $this->createdAt = new \DateTimeImmutable();
    }

    public function getId(): int
    {
        return (int) $this->id;
    }

    public function getListId(): int
    {
        return $this->list->getId();
    }

    public function update(string $title, ?\DateTimeImmutable $due, string $priority): void
    {
        $this->title = $title;
        $this->due = $due;
        $this->priority = $priority;
    }

    public function toggle(): void
    {
        $this->done = !$this->done;
    }
}
