<?php

namespace App\Service;

use App\Entity\ApiToken;
use App\Entity\Member;
use App\Entity\Task;
use App\Entity\TodoList;
use App\Entity\User;
use Doctrine\DBAL\Connection;
use Doctrine\DBAL\ParameterType;
use Doctrine\ORM\EntityManagerInterface;

/**
 * Write-side operations. Callers check access rights before calling these methods.
 */
final class TodoWriter
{
    public function __construct(
        private readonly EntityManagerInterface $em,
        private readonly Connection $db,
    ) {
    }

    public function createList(User $owner, string $name): int
    {
        $list = new TodoList($name);
        $this->em->persist($list);
        $this->em->persist(new Member($list, $owner, Member::OWNER));
        $this->em->flush();

        return $list->getId();
    }

    public function renameList(int $listId, string $name): void
    {
        $this->db->executeStatement('UPDATE lists SET name = ? WHERE id = ?', [$name, $listId], [ParameterType::STRING, ParameterType::INTEGER]);
    }

    /** Tasks, tags, task tags and members go with the list (ON DELETE CASCADE). */
    public function deleteList(int $listId): void
    {
        $this->db->executeStatement('DELETE FROM lists WHERE id = ?', [$listId], [ParameterType::INTEGER]);
    }

    public function createTask(int $listId, string $title, ?string $due, string $priority): int
    {
        $task = new Task(
            $this->em->getReference(TodoList::class, $listId),
            $title,
            null === $due ? null : new \DateTimeImmutable($due.' 00:00:00', new \DateTimeZone('UTC')),
            $priority,
        );
        $this->em->persist($task);
        $this->em->flush();

        return $task->getId();
    }

    public function updateTask(int $taskId, string $title, ?string $due, string $priority): void
    {
        $this->db->executeStatement(
            'UPDATE tasks SET title = ?, due = CAST(? AS date), priority = ? WHERE id = ?',
            [$title, $due, $priority, $taskId],
            [ParameterType::STRING, null === $due ? ParameterType::NULL : ParameterType::STRING, ParameterType::STRING, ParameterType::INTEGER],
        );
    }

    public function toggleTask(int $taskId): void
    {
        $this->db->executeStatement('UPDATE tasks SET done = NOT done WHERE id = ?', [$taskId], [ParameterType::INTEGER]);
    }

    public function deleteTask(int $taskId): void
    {
        $this->db->executeStatement('DELETE FROM tasks WHERE id = ?', [$taskId], [ParameterType::INTEGER]);
    }

    /**
     * Adds a tag to a task, creating the tag in the list when the name is new.
     *
     * @return bool false when the task already has the maximum number of tags
     */
    public function addTag(int $taskId, int $listId, string $name): bool
    {
        return $this->db->transactional(function (Connection $db) use ($taskId, $listId, $name): bool {
            // Lock the task row so that concurrent additions cannot exceed the limit.
            $db->executeQuery('SELECT 1 FROM tasks WHERE id = ? FOR UPDATE', [$taskId], [ParameterType::INTEGER]);
            $existing = $db->fetchOne(
                'SELECT g.id FROM tags g JOIN task_tags tt ON tt.tag_id = g.id AND tt.task_id = ? WHERE g.list_id = ? AND g.name = ?',
                [$taskId, $listId, $name],
                [ParameterType::INTEGER, ParameterType::INTEGER, ParameterType::STRING],
            );
            if (false !== $existing) {
                return true;
            }
            $count = (int) $db->fetchOne('SELECT count(*) FROM task_tags WHERE task_id = ?', [$taskId], [ParameterType::INTEGER]);
            if ($count >= Validation::TAGS_PER_TASK) {
                return false;
            }
            $tagId = $db->fetchOne(
                'INSERT INTO tags (list_id, name) VALUES (?, ?) ON CONFLICT (list_id, name) DO UPDATE SET name = EXCLUDED.name RETURNING id',
                [$listId, $name],
                [ParameterType::INTEGER, ParameterType::STRING],
            );
            $db->executeStatement('INSERT INTO task_tags (task_id, tag_id) VALUES (?, ?)', [$taskId, $tagId], [ParameterType::INTEGER, ParameterType::INTEGER]);

            return true;
        });
    }

    public function removeTag(int $taskId, int $tagId): void
    {
        $this->db->executeStatement('DELETE FROM task_tags WHERE task_id = ? AND tag_id = ?', [$taskId, $tagId], [ParameterType::INTEGER, ParameterType::INTEGER]);
    }

    /**
     * @return string|null an error message, or null on success
     */
    public function share(int $listId, string $email, string $role): ?string
    {
        $userId = $this->db->fetchOne('SELECT id FROM users WHERE lower(email) = lower(?)', [$email]);
        if (false === $userId) {
            return 'Aucun compte n’utilise cette adresse.';
        }
        $inserted = $this->db->executeStatement(
            'INSERT INTO members (list_id, user_id, role) VALUES (?, ?, ?) ON CONFLICT (list_id, user_id) DO NOTHING',
            [$listId, (int) $userId, $role],
            [ParameterType::INTEGER, ParameterType::INTEGER, ParameterType::STRING],
        );

        return 0 === $inserted ? 'Cet utilisateur est déjà membre de la liste.' : null;
    }

    public function revoke(int $listId, int $userId): void
    {
        $this->db->executeStatement(
            "DELETE FROM members WHERE list_id = ? AND user_id = ? AND role <> 'owner'",
            [$listId, $userId],
            [ParameterType::INTEGER, ParameterType::INTEGER],
        );
    }

    /** Creates an API token and returns it in clear, once. */
    public function createToken(User $user): string
    {
        $token = 'tdo_'.bin2hex(random_bytes(24));
        $this->em->persist(new ApiToken($this->em->getReference(User::class, $user->getId()), ApiToken::hash($token)));
        $this->em->flush();

        return $token;
    }
}
