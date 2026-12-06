<?php

namespace App\Controller;

use App\Http\TaskFilter;
use App\Service\TodoWriter;
use App\Service\Validation;
use Symfony\Component\HttpFoundation\JsonResponse;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\Routing\Attribute\Route;

/**
 * JSON API, authenticated by bearer token (see ApiTokenAuthenticator).
 */
#[Route('/api')]
final class ApiController extends BaseController
{
    #[Route('/lists', name: 'api_lists', methods: ['GET'])]
    public function lists(): JsonResponse
    {
        return $this->json(['rows' => $this->queries->accessibleLists($this->currentUser()->getId()), 'next_cursor' => null]);
    }

    #[Route('/lists/{id<\d{1,18}>}/tasks', name: 'api_tasks', methods: ['GET'])]
    public function tasks(int $id, Request $request): JsonResponse
    {
        if (null === $this->role($id)) {
            return self::error('not_found', 404);
        }
        try {
            $filter = TaskFilter::fromQuery($request->query);
        } catch (\InvalidArgumentException) {
            return self::error('invalid_query', 400);
        }
        $page = $this->queries->listTasks($id, $filter->done, $filter->tagId, $filter->cursor);
        $rows = array_map(static fn (array $t) => [
            'id' => $t['id'],
            'title' => $t['title'],
            'done' => $t['done'],
            'due' => $t['due'],
            'priority' => $t['priority'],
            'tags' => $t['tags'],
        ], $page['rows']);

        return $this->json(['rows' => $rows, 'next_cursor' => $page['next']?->encode()]);
    }

    #[Route('/lists/{id<\d{1,18}>}/tasks', name: 'api_task_create', methods: ['POST'])]
    public function createTask(int $id, Request $request, TodoWriter $writer): JsonResponse
    {
        $role = $this->role($id);
        if (null === $role) {
            return self::error('not_found', 404);
        }
        if (self::level($role) < self::WRITE) {
            return self::error('forbidden', 403);
        }
        try {
            $body = json_decode($request->getContent(), true, 8, \JSON_THROW_ON_ERROR);
        } catch (\JsonException) {
            return self::error('invalid_json', 400);
        }
        if (!\is_array($body) || array_is_list($body) && [] !== $body) {
            return self::error('invalid_json', 400);
        }
        $title = Validation::title($body['title'] ?? null);
        if (null === $title) {
            return self::error('invalid_title', 400);
        }
        $due = null;
        if (null !== ($body['due'] ?? null)) {
            $due = Validation::date($body['due']);
            if (null === $due) {
                return self::error('invalid_due', 400);
            }
        }
        $priority = 'normal';
        if (\array_key_exists('priority', $body)) {
            $priority = Validation::priority($body['priority']);
            if (null === $priority) {
                return self::error('invalid_priority', 400);
            }
        }

        return $this->json(['id' => $writer->createTask($id, $title, $due, $priority)], 201);
    }

    private function role(int $listId): ?string
    {
        return $this->queries->listWithRole($listId, $this->currentUser()->getId())['role'] ?? null;
    }

    private static function error(string $code, int $status): JsonResponse
    {
        return new JsonResponse(['error' => ['code' => $code]], $status);
    }
}
