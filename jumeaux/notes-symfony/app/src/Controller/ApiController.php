<?php

namespace App\Controller;

use App\Domain\Db;
use App\Domain\DomainError;
use App\Domain\Notebooks;
use App\Domain\Notes;
use App\Domain\Text;
use App\Domain\User;
use Symfony\Component\HttpFoundation\JsonResponse;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\Routing\Attribute\Route;

/** JSON API of annex B. The Gate has already checked the bearer token. */
#[Route('/api')]
final class ApiController
{
    private const ID = ['id' => '\d{1,18}'];

    public function __construct(private readonly Db $db, private readonly Notebooks $notebooks, private readonly Notes $notes)
    {
    }

    #[Route('/me', methods: ['GET'])]
    public function me(Request $request): JsonResponse
    {
        $me = self::user($request);

        return self::json(['email' => $me->email, 'name' => $me->name]);
    }

    #[Route('/notebooks', methods: ['GET'])]
    public function notebooks(Request $request): JsonResponse
    {
        return self::json(['rows' => array_map(self::notebook(...), $this->notebooks->mine(self::user($request)->id)), 'next_cursor' => null]);
    }

    #[Route('/notebooks', methods: ['POST'])]
    public function createNotebook(Request $request): JsonResponse
    {
        $me = self::user($request)->id;
        $body = self::body($request);
        $id = $this->notebooks->create($me, self::required($body, 'name'));

        return self::json(self::notebook($this->notebooks->get($me, $id)), 201);
    }

    #[Route('/notebooks/{id}', requirements: self::ID, methods: ['GET'])]
    public function notebook_(Request $request, int $id): JsonResponse
    {
        return self::json(self::notebook($this->notebooks->get(self::user($request)->id, $id)));
    }

    #[Route('/notebooks/{id}', requirements: self::ID, methods: ['PATCH'])]
    public function renameNotebook(Request $request, int $id): JsonResponse
    {
        $me = self::user($request)->id;
        $this->db->role($me, $id, 'owner');
        $this->notebooks->rename($me, $id, self::required(self::body($request), 'name'));

        return self::json(self::notebook($this->notebooks->get($me, $id)));
    }

    #[Route('/notebooks/{id}', requirements: self::ID, methods: ['DELETE'])]
    public function deleteNotebook(Request $request, int $id): Response
    {
        $this->notebooks->delete(self::user($request)->id, $id);

        return new Response(null, 204);
    }

    #[Route('/notebooks/{id}/members', requirements: self::ID, methods: ['GET'])]
    public function members(Request $request, int $id): JsonResponse
    {
        return self::json(['rows' => array_map(self::member(...), $this->notebooks->members(self::user($request)->id, $id)), 'next_cursor' => null]);
    }

    #[Route('/notebooks/{id}/members', requirements: self::ID, methods: ['POST'])]
    public function invite(Request $request, int $id): JsonResponse
    {
        $me = self::user($request)->id;
        $this->db->role($me, $id, 'owner');
        $body = self::body($request);
        $user = $this->notebooks->invite($me, $id, self::required($body, 'email'), self::required($body, 'role'));

        return self::json(self::member($this->notebooks->member($id, $user)), 201);
    }

    #[Route('/notebooks/{id}/members/{user}', requirements: ['id' => '\d{1,18}', 'user' => '\d{1,18}'], methods: ['PATCH'])]
    public function changeRole(Request $request, int $id, int $user): JsonResponse
    {
        $me = self::user($request)->id;
        $this->db->role($me, $id, 'owner');
        $this->notebooks->changeRole($me, $id, $user, self::required(self::body($request), 'role'));

        return self::json(self::member($this->notebooks->member($id, $user)));
    }

    #[Route('/notebooks/{id}/members/{user}', requirements: ['id' => '\d{1,18}', 'user' => '\d{1,18}'], methods: ['DELETE'])]
    public function removeMember(Request $request, int $id, int $user): Response
    {
        $this->notebooks->remove(self::user($request)->id, $id, $user);

        return new Response(null, 204);
    }

    #[Route('/notebooks/{id}/owner', requirements: self::ID, methods: ['POST'])]
    public function transfer(Request $request, int $id): JsonResponse
    {
        $me = self::user($request)->id;
        $this->db->role($me, $id, 'owner');
        $this->notebooks->transfer($me, $id, self::required(self::body($request), 'user_id'));

        return self::json(self::notebook($this->notebooks->get($me, $id)));
    }

    #[Route('/notebooks/{id}/notes', requirements: self::ID, methods: ['GET'])]
    public function notesOf(Request $request, int $id): JsonResponse
    {
        $pinned = self::param($request, 'pinned');
        if (null !== $pinned && 'true' !== $pinned && 'false' !== $pinned) {
            throw DomainError::invalid('pinned must be true or false.');
        }
        $keyword = self::param($request, 'keyword');
        $page = $this->notes->list(self::user($request)->id, $id, 'true' === $pinned, null === $keyword || '' === $keyword ? null : $keyword,
            self::param($request, 'cursor'), Db::limit(self::param($request, 'limit'), 20));

        return $this->notePage($page);
    }

    #[Route('/notebooks/{id}/notes', requirements: self::ID, methods: ['POST'])]
    public function createNote(Request $request, int $id): JsonResponse
    {
        $me = self::user($request)->id;
        $this->db->role($me, $id, 'editor');
        $b = self::body($request);
        if (\array_key_exists('remind_on', $b) && null !== $b['remind_on'] && (!\is_string($b['remind_on']) || '' === $b['remind_on'])) {
            throw DomainError::invalid('The date must be written YYYY-MM-DD.');
        }
        $note = $this->notes->create($me, $id, self::required($b, 'title'), $b['body'] ?? '',
            $b['pinned'] ?? false, $b['remind_on'] ?? null, $b['keywords'] ?? []);

        return self::json($this->note($me, $note), 201);
    }

    #[Route('/notes/{id}', requirements: self::ID, methods: ['GET'])]
    public function getNote(Request $request, int $id): JsonResponse
    {
        return self::json($this->note(self::user($request)->id, $id));
    }

    #[Route('/notes/{id}', requirements: self::ID, methods: ['PUT'])]
    public function putNote(Request $request, int $id): JsonResponse
    {
        $me = self::user($request)->id;
        [, $role] = $this->notes->get($me, $id);
        Db::need($role, 'editor');
        $b = self::body($request);
        $version = self::required($b, 'version');
        if (!\is_int($version)) {
            throw DomainError::invalid('version must be an integer.');
        }
        $this->notes->update($me, $id, self::required($b, 'title'), self::required($b, 'body'), $version);

        return self::json($this->note($me, $id));
    }

    #[Route('/notes/{id}', requirements: self::ID, methods: ['PATCH'])]
    public function patchNote(Request $request, int $id): JsonResponse
    {
        $me = self::user($request)->id;
        [, $role] = $this->notes->get($me, $id);
        Db::need($role, 'editor');
        $this->notes->patch($me, $id, self::body($request));

        return self::json($this->note($me, $id));
    }

    #[Route('/notes/{id}', requirements: self::ID, methods: ['DELETE'])]
    public function deleteNote(Request $request, int $id): Response
    {
        $this->notes->delete(self::user($request)->id, $id);

        return new Response(null, 204);
    }

    #[Route('/notes/{id}/versions', requirements: self::ID, methods: ['GET'])]
    public function versions(Request $request, int $id): JsonResponse
    {
        $page = $this->notes->versions(self::user($request)->id, $id, self::param($request, 'cursor'), Db::limit(self::param($request, 'limit'), 20));

        return self::json([
            'rows' => array_map(static fn (array $v) => [
                'version' => $v['version'],
                'title' => $v['title'],
                'body' => $v['body'],
                'author' => ['email' => $v['author_email'], 'name' => $v['author_name']],
                'created_at' => Text::instant($v['created_at']),
            ], $page['rows']),
            'next_cursor' => $page['next'],
        ]);
    }

    #[Route('/notes/{id}/versions/{version}/restore', requirements: ['id' => '\d{1,18}', 'version' => '\d{1,9}'], methods: ['POST'])]
    public function restore(Request $request, int $id, int $version): JsonResponse
    {
        $me = self::user($request)->id;
        $this->notes->restore($me, $id, $version);

        return self::json($this->note($me, $id));
    }

    #[Route('/search', methods: ['GET'])]
    public function search(Request $request): JsonResponse
    {
        $q = self::param($request, 'q');
        if (null === $q) {
            throw DomainError::invalid('q is required.');
        }

        return $this->notePage($this->notes->search(self::user($request)->id, $q, self::param($request, 'cursor'), Db::limit(self::param($request, 'limit'), 20)));
    }

    #[Route('/reminders', methods: ['GET'])]
    public function reminders(Request $request): JsonResponse
    {
        return $this->notePage($this->notes->reminders(self::user($request)->id, self::param($request, 'cursor'), Db::limit(self::param($request, 'limit'), 20)));
    }

    #[Route('/{any}', requirements: ['any' => '.*'], priority: -10)]
    public function notFound(): JsonResponse
    {
        throw DomainError::notFound();
    }

    private function note(int $me, int $id): array
    {
        [$note] = $this->notes->get($me, $id);

        return self::noteJson($note);
    }

    private function notePage(array $page): JsonResponse
    {
        return self::json(['rows' => array_map(self::noteJson(...), $page['rows']), 'next_cursor' => $page['next']]);
    }

    private static function noteJson(array $n): array
    {
        return [
            'id' => $n['id'],
            'notebook_id' => $n['notebook_id'],
            'title' => $n['title'],
            'body' => $n['body'],
            'author' => ['email' => $n['author_email'], 'name' => $n['author_name']],
            'version' => $n['version'],
            'created_at' => Text::instant($n['created_at']),
            'updated_at' => Text::instant($n['updated_at']),
            'pinned' => $n['pinned'],
            'remind_on' => $n['remind_on'],
            'keywords' => $n['keywords'],
            'attachment_count' => $n['attachment_count'],
        ];
    }

    private static function notebook(array $b): array
    {
        return [
            'id' => $b['id'],
            'name' => $b['name'],
            'role' => $b['role'],
            'note_count' => $b['note_count'],
            'created_at' => Text::instant($b['created_at']),
        ];
    }

    private static function member(array $m): array
    {
        return ['user_id' => $m['user_id'], 'email' => $m['email'], 'name' => $m['name'], 'role' => $m['role']];
    }

    private static function user(Request $request): User
    {
        return $request->attributes->get('_me');
    }

    private static function json(mixed $data, int $status = 200): JsonResponse
    {
        $response = new JsonResponse(null, $status);
        $response->setEncodingOptions(\JSON_UNESCAPED_UNICODE | \JSON_UNESCAPED_SLASHES | \JSON_HEX_TAG | \JSON_HEX_AMP);

        return $response->setData($data);
    }

    private static function body(Request $request): array
    {
        try {
            $data = json_decode($request->getContent(), true, 32, \JSON_THROW_ON_ERROR);
        } catch (\JsonException) {
            throw DomainError::invalid('The body must be a JSON object.');
        }
        if (!\is_array($data) || (array_is_list($data) && [] !== $data)) {
            throw DomainError::invalid('The body must be a JSON object.');
        }

        return $data;
    }

    private static function required(array $body, string $field): mixed
    {
        if (!\array_key_exists($field, $body)) {
            throw DomainError::invalid("$field is required.");
        }
        if (\in_array($field, ['name', 'title', 'body', 'email', 'role'], true) && !\is_string($body[$field])) {
            throw DomainError::invalid("$field must be text.");
        }

        return $body[$field];
    }

    private static function param(Request $request, string $name): ?string
    {
        $all = $request->query->all();
        if (!\array_key_exists($name, $all)) {
            return null;
        }
        if (!\is_string($all[$name])) {
            throw DomainError::invalid("$name is malformed.");
        }

        return $all[$name];
    }
}
