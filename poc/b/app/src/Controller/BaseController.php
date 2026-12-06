<?php

namespace App\Controller;

use App\Entity\User;
use App\Service\TodoQueries;
use Symfony\Bundle\FrameworkBundle\Controller\AbstractController;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpKernel\Exception\AccessDeniedHttpException;
use Symfony\Component\HttpKernel\Exception\NotFoundHttpException;

abstract class BaseController extends AbstractController
{
    /** CSRF token id shared by every form of a session (login and logout have their own). */
    public const CSRF_ID = 'app';

    protected const READ = 1;
    protected const WRITE = 2;
    protected const OWNER = 3;

    private const LEVELS = ['read' => self::READ, 'write' => self::WRITE, 'owner' => self::OWNER];

    public function __construct(protected readonly TodoQueries $queries)
    {
    }

    protected function currentUser(): User
    {
        $user = $this->getUser();
        if (!$user instanceof User) {
            throw new AccessDeniedHttpException();
        }

        return $user;
    }

    protected static function level(?string $role): int
    {
        return null === $role ? 0 : self::LEVELS[$role];
    }

    /**
     * Returns the list with the current user's role. A list the user cannot read
     * answers 404 (its existence is not disclosed); a missing right answers 403.
     *
     * @return array{id: int, name: string, role: string}
     */
    protected function requireList(int $listId, int $level): array
    {
        $list = $this->queries->listWithRole($listId, $this->currentUser()->getId());
        if (null === $list || null === $list['role']) {
            throw new NotFoundHttpException('List not found.');
        }
        if (self::level($list['role']) < $level) {
            throw new AccessDeniedHttpException('Not allowed.');
        }

        return $list;
    }

    /**
     * @return array<string, mixed>
     */
    protected function requireTask(int $taskId, int $level): array
    {
        $task = $this->queries->taskWithRole($taskId, $this->currentUser()->getId());
        if (null === $task || null === $task['role']) {
            throw new NotFoundHttpException('Task not found.');
        }
        if (self::level($task['role']) < $level) {
            throw new AccessDeniedHttpException('Not allowed.');
        }

        return $task;
    }

    protected function checkCsrf(Request $request): void
    {
        if (!$this->isCsrfTokenValid(self::CSRF_ID, (string) $request->request->get('_token'))) {
            throw new AccessDeniedHttpException('Invalid CSRF token.');
        }
    }
}
