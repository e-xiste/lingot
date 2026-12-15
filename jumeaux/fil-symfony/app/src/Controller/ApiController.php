<?php

namespace App\Controller;

use App\Domain\Cursor;
use App\Domain\Invalid;
use App\Domain\NotFound;
use App\Domain\Reader;
use App\Domain\Social;
use App\Domain\Text;
use App\Security\User;
use Symfony\Component\HttpFoundation\JsonResponse;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\Routing\Attribute\Route;
use Symfony\Component\Security\Http\Attribute\CurrentUser;

/** JSON API of annex B. The firewall has already checked the bearer token. */
#[Route('/api', format: 'json')]
final class ApiController
{
    private const ID = '\d{1,18}';

    public function __construct(private readonly Reader $reader, private readonly Social $social)
    {
    }

    public static function message(array $p): array
    {
        return [
            'id' => (int) $p['id'],
            'author' => ['handle' => $p['handle'], 'name' => $p['name']],
            'body' => $p['body'],
            'created_at' => Text::instant((int) $p['ts']),
            'reply_to' => null === $p['reply_to'] ? null : (int) $p['reply_to'],
            'reply_to_deleted' => (bool) $p['reply_to_deleted'],
            'like_count' => (int) $p['like_count'],
            'reply_count' => (int) $p['reply_count'],
            'is_liked' => (bool) $p['liked'],
        ];
    }

    private static function account(array $a, int $me): array
    {
        return [
            'handle' => $a['handle'],
            'name' => $a['name'],
            'post_count' => (int) $a['post_count'],
            'follower_count' => (int) $a['follower_count'],
            'following_count' => (int) $a['following_count'],
            'is_followed' => (bool) $a['is_followed'],
            'is_me' => (int) $a['id'] === $me,
        ];
    }

    private static function rows(array $page, callable $map): JsonResponse
    {
        return new JsonResponse(['rows' => array_map($map, $page[0]), 'next_cursor' => $page[1]]);
    }

    private static function limit(Request $r): int
    {
        return Cursor::limit($r->query->has('limit') ? (string) $r->query->get('limit') : null);
    }

    private function accountOr404(string $handle, int $me): array
    {
        return $this->reader->account($handle, $me) ?? throw new NotFound();
    }

    #[Route('/me', methods: ['GET'])]
    public function me(#[CurrentUser] User $me): JsonResponse
    {
        $data = self::account($this->reader->accountById($me->id, $me->id), $me->id);
        $data['unread_count'] = $this->reader->unreadCount($me->id);

        return new JsonResponse($data);
    }

    #[Route('/feed', methods: ['GET'])]
    public function feed(#[CurrentUser] User $me, Request $r): JsonResponse
    {
        return self::rows($this->reader->feed($me->id, $r->query->get('cursor'), self::limit($r)), self::message(...));
    }

    #[Route('/posts', methods: ['POST'])]
    public function publish(#[CurrentUser] User $me, Request $r): JsonResponse
    {
        try {
            $data = json_decode($r->getContent(), true, 8, \JSON_THROW_ON_ERROR);
        } catch (\JsonException) {
            throw new Invalid('Malformed JSON.');
        }
        if (!\is_array($data) || !\array_key_exists('body', $data)) {
            throw new Invalid('body is required.');
        }
        $replyTo = $data['reply_to'] ?? null;
        if (null !== $replyTo && (!\is_int($replyTo) || $replyTo < 1)) {
            throw new Invalid('reply_to must be a post id.');
        }
        try {
            $id = $this->social->publish($me->id, $data['body'], $replyTo);
        } catch (NotFound) {
            throw new Invalid('reply_to does not exist.');
        }

        return new JsonResponse(self::message($this->reader->post($id, $me->id)), 201);
    }

    #[Route('/posts/{id}', requirements: ['id' => self::ID], methods: ['GET'])]
    public function post(#[CurrentUser] User $me, int $id): JsonResponse
    {
        return new JsonResponse(self::message($this->reader->post($id, $me->id) ?? throw new NotFound()));
    }

    #[Route('/posts/{id}', requirements: ['id' => self::ID], methods: ['DELETE'])]
    public function delete(#[CurrentUser] User $me, int $id): Response
    {
        $this->social->delete($me->id, $id);

        return new Response(null, 204);
    }

    #[Route('/posts/{id}/replies', requirements: ['id' => self::ID], methods: ['GET'])]
    public function replies(#[CurrentUser] User $me, int $id, Request $r): JsonResponse
    {
        $limit = self::limit($r);
        if (null === $this->reader->post($id, 0)) {
            throw new NotFound();
        }

        return self::rows($this->reader->replies($id, $me->id, $r->query->get('cursor'), $limit), self::message(...));
    }

    #[Route('/posts/{id}/like', requirements: ['id' => self::ID], methods: ['PUT', 'DELETE'])]
    public function like(#[CurrentUser] User $me, int $id, Request $r): JsonResponse
    {
        $r->isMethod('PUT') ? $this->social->like($me->id, $id) : $this->social->unlike($me->id, $id);

        return new JsonResponse(self::message($this->reader->post($id, $me->id) ?? throw new NotFound()));
    }

    #[Route('/users/{handle}', methods: ['GET'])]
    public function user(#[CurrentUser] User $me, string $handle): JsonResponse
    {
        return new JsonResponse(self::account($this->accountOr404($handle, $me->id), $me->id));
    }

    #[Route('/users/{handle}/posts', methods: ['GET'])]
    public function userPosts(#[CurrentUser] User $me, string $handle, Request $r): JsonResponse
    {
        $limit = self::limit($r);
        $a = $this->accountOr404($handle, $me->id);

        return self::rows($this->reader->userPosts((int) $a['id'], $me->id, $r->query->get('cursor'), $limit), self::message(...));
    }

    #[Route('/users/{handle}/{side}', requirements: ['side' => 'followers|following'], methods: ['GET'])]
    public function follows(#[CurrentUser] User $me, string $handle, string $side, Request $r): JsonResponse
    {
        $limit = self::limit($r);
        $a = $this->accountOr404($handle, $me->id);

        return self::rows(
            $this->reader->follows((int) $a['id'], $side, $r->query->get('cursor'), $limit),
            static fn ($u) => ['handle' => $u['handle'], 'name' => $u['name']],
        );
    }

    #[Route('/users/{handle}/follow', methods: ['PUT', 'DELETE'])]
    public function follow(#[CurrentUser] User $me, string $handle, Request $r): JsonResponse
    {
        $a = $this->accountOr404($handle, $me->id);
        $r->isMethod('PUT') ? $this->social->follow($me->id, (int) $a['id']) : $this->social->unfollow($me->id, (int) $a['id']);

        return new JsonResponse(self::account($this->reader->accountById((int) $a['id'], $me->id), $me->id));
    }

    #[Route('/notifications', methods: ['GET'])]
    public function notifications(#[CurrentUser] User $me, Request $r): JsonResponse
    {
        return self::rows(
            $this->reader->notifications($me->id, $r->query->get('cursor'), self::limit($r)),
            static fn ($n) => [
                'id' => (int) $n['id'],
                'kind' => $n['kind'],
                'actor' => ['handle' => $n['handle'], 'name' => $n['name']],
                'post_id' => null === $n['post_id'] ? null : (int) $n['post_id'],
                'unread' => (bool) $n['unread'],
                'created_at' => Text::instant((int) $n['ts']),
            ],
        );
    }

    #[Route('/notifications/read', methods: ['POST'])]
    public function markRead(#[CurrentUser] User $me): Response
    {
        $this->social->markAllRead($me->id);

        return new Response(null, 204);
    }

    #[Route('/search', methods: ['GET'])]
    public function search(Request $r): JsonResponse
    {
        if (!$r->query->has('q')) {
            throw new Invalid('q is required.');
        }

        return new JsonResponse(['rows' => $this->reader->search($r->query->get('q'))]);
    }
}
