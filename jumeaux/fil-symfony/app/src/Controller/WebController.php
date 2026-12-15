<?php

namespace App\Controller;

use App\Domain\Invalid;
use App\Domain\NotFound;
use App\Domain\Reader;
use App\Domain\Social;
use App\Security\User;
use Symfony\Bundle\FrameworkBundle\Controller\AbstractController;
use Symfony\Bundle\SecurityBundle\Security;
use Symfony\Component\HttpFoundation\RedirectResponse;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\Routing\Attribute\Route;
use Symfony\Component\Security\Http\Attribute\IsGranted;
use Symfony\Component\Security\Http\Authentication\AuthenticationUtils;

/** HTML pages of annex A. Every form posts, then redirects (or shows a form-error). */
final class WebController extends AbstractController
{
    private const ID = '\d{1,18}';

    public function __construct(private readonly Reader $reader, private readonly Social $social)
    {
    }

    private function me(): ?User
    {
        $user = $this->getUser();

        return $user instanceof User ? $user : null;
    }

    private function viewerId(): int
    {
        return $this->me()?->id ?? 0;
    }

    /** The "back" field of a form, restricted to a local path. */
    private function back(Request $request, string $default = '/'): RedirectResponse
    {
        $back = $request->request->get('back');
        if (!\is_string($back) || !preg_match('#^/(?![/\\\\])[^\s]*$#D', $back)) {
            $back = $default;
        }

        return new RedirectResponse($back, 303);
    }

    #[Route('/signup', name: 'signup', methods: ['GET', 'POST'])]
    public function signup(Request $request, Security $security): Response
    {
        $error = null;
        $form = ['email' => '', 'handle' => '', 'name' => ''];
        if ($request->isMethod('POST')) {
            $p = $request->request;
            $form = ['email' => (string) $p->get('email'), 'handle' => (string) $p->get('handle'), 'name' => (string) $p->get('name')];
            try {
                $user = $this->social->signup($p->get('email'), $p->get('password'), $p->get('handle'), $p->get('name'));
                $security->login($user, 'form_login', 'main');

                return new RedirectResponse('/', 303);
            } catch (Invalid $e) {
                $error = $e->getMessage();
            }
        }

        return $this->render('signup.html.twig', ['error' => $error, 'form' => $form], new Response(status: $error ? 422 : 200));
    }

    #[Route('/login', name: 'login', methods: ['GET', 'POST'])]
    public function login(AuthenticationUtils $auth): Response
    {
        $error = $auth->getLastAuthenticationError();

        return $this->render('login.html.twig', [
            'error' => $error ? 'Wrong e-mail address or password.' : null,
            'email' => $auth->getLastUsername(),
        ]);
    }

    #[Route('/logout', name: 'logout', methods: ['GET', 'POST'])]
    public function logout(): never
    {
        throw new \LogicException('Handled by the firewall.');
    }

    #[Route('/', name: 'home', methods: ['GET', 'POST'])]
    #[IsGranted('ROLE_USER')]
    public function home(Request $request): Response
    {
        $me = $this->me();
        $error = null;
        $draft = '';
        if ($request->isMethod('POST')) {
            $draft = (string) $request->request->get('body');
            try {
                $this->social->publish($me->id, $request->request->get('body'));

                return new RedirectResponse('/', 303);
            } catch (Invalid $e) {
                $error = $e->getMessage();
            }
        }
        $cursor = $request->query->get('cursor');
        [$posts, $next] = $this->reader->feed($me->id, $cursor, 20);

        return $this->render('home.html.twig', [
            'posts' => $posts, 'next' => $next, 'error' => $error, 'draft' => $draft,
            'live' => null === $cursor || '' === $cursor,
        ], new Response(status: $error ? 422 : 200));
    }

    /** Polled by live.js: the head of the feed, newer than the given post. */
    #[Route('/feed/live', name: 'feed_live', methods: ['GET'])]
    #[IsGranted('ROLE_USER')]
    public function live(Request $request): Response
    {
        $after = $request->query->getInt('after');
        [$posts] = $this->reader->feed($this->me()->id, null, 20);
        // A window below "after": a post whose transaction committed late
        // still shows up; the script skips the posts it already has.
        $posts = array_values(array_filter($posts, static fn ($p) => $p['id'] > $after - 50));

        $response = $this->render('_posts.html.twig', ['posts' => $posts, 'back' => '/']);
        $response->headers->set('Cache-Control', 'no-store');

        return $response;
    }

    #[Route('/u/{handle}', name: 'profile', methods: ['GET'])]
    public function profile(string $handle, Request $request): Response
    {
        $account = $this->reader->account($handle, $this->viewerId()) ?? throw $this->createNotFoundException();
        [$posts, $next] = $this->reader->userPosts((int) $account['id'], $this->viewerId(), $request->query->get('cursor'), 20);

        return $this->render('profile.html.twig', ['account' => $account, 'posts' => $posts, 'next' => $next]);
    }

    #[Route('/u/{handle}/{side}', name: 'follow_list', requirements: ['side' => 'followers|following'], methods: ['GET'])]
    #[IsGranted('ROLE_USER')]
    public function followList(string $handle, string $side, Request $request): Response
    {
        $account = $this->reader->account($handle, 0) ?? throw $this->createNotFoundException();
        [$rows, $next] = $this->reader->follows((int) $account['id'], $side, $request->query->get('cursor'), 50);

        return $this->render('accounts.html.twig', ['account' => $account, 'side' => $side, 'rows' => $rows, 'next' => $next]);
    }

    #[Route('/u/{handle}/{action}', name: 'follow', requirements: ['action' => 'follow|unfollow'], methods: ['POST'])]
    #[IsGranted('ROLE_USER')]
    public function follow(string $handle, string $action, Request $request): Response
    {
        $account = $this->reader->account($handle, 0) ?? throw $this->createNotFoundException();
        $me = $this->me()->id;
        if ($me === (int) $account['id']) {
            throw $this->createAccessDeniedException('You cannot follow yourself.');
        }
        'follow' === $action ? $this->social->follow($me, (int) $account['id']) : $this->social->unfollow($me, (int) $account['id']);

        return $this->back($request, '/u/'.$handle);
    }

    #[Route('/p/{id}', name: 'post', requirements: ['id' => self::ID], methods: ['GET'])]
    public function post(int $id, Request $request): Response
    {
        return $this->renderPost($id, $request);
    }

    private function renderPost(int $id, Request $request, ?string $error = null, string $draft = ''): Response
    {
        $post = $this->reader->post($id, $this->viewerId()) ?? throw $this->createNotFoundException();
        [$replies, $next] = $this->reader->replies($id, $this->viewerId(), $request->query->get('cursor'), 20);

        return $this->render('post.html.twig', [
            'post' => $post, 'replies' => $replies, 'next' => $next, 'error' => $error, 'draft' => $draft,
        ], new Response(status: $error ? 422 : 200));
    }

    #[Route('/p/{id}/reply', name: 'reply', requirements: ['id' => self::ID], methods: ['POST'])]
    #[IsGranted('ROLE_USER')]
    public function reply(int $id, Request $request): Response
    {
        try {
            $this->social->publish($this->me()->id, $request->request->get('body'), $id);
        } catch (Invalid $e) {
            return $this->renderPost($id, $request, $e->getMessage(), (string) $request->request->get('body'));
        }

        return new RedirectResponse('/p/'.$id, 303);
    }

    #[Route('/p/{id}/{action}', name: 'like', requirements: ['id' => self::ID, 'action' => 'like|unlike'], methods: ['POST'])]
    #[IsGranted('ROLE_USER')]
    public function like(int $id, string $action, Request $request): Response
    {
        'like' === $action ? $this->social->like($this->me()->id, $id) : $this->social->unlike($this->me()->id, $id);

        return $this->back($request, '/p/'.$id);
    }

    #[Route('/p/{id}/delete', name: 'delete', requirements: ['id' => self::ID], methods: ['POST'])]
    #[IsGranted('ROLE_USER')]
    public function delete(int $id): Response
    {
        try {
            $this->social->delete($this->me()->id, $id);
        } catch (NotFound) {
            // Someone else's post, or no post: nothing is changed.
            throw $this->reader->post($id, 0) ? $this->createAccessDeniedException() : $this->createNotFoundException();
        }

        return new RedirectResponse('/', 303);
    }

    #[Route('/notifications', name: 'notifications', methods: ['GET'])]
    #[IsGranted('ROLE_USER')]
    public function notifications(Request $request): Response
    {
        [$rows, $next] = $this->reader->notifications($this->me()->id, $request->query->get('cursor'), 20);

        return $this->render('notifications.html.twig', ['rows' => $rows, 'next' => $next]);
    }

    #[Route('/notifications/read', name: 'notifications_read', methods: ['POST'])]
    #[IsGranted('ROLE_USER')]
    public function markRead(Request $request): Response
    {
        $this->social->markAllRead($this->me()->id);

        return $this->back($request, '/notifications');
    }

    #[Route('/search', name: 'search', methods: ['GET'])]
    #[IsGranted('ROLE_USER')]
    public function search(Request $request): Response
    {
        $q = $request->query->get('q');
        $rows = [];
        $error = null;
        if (null !== $q && '' !== trim($q)) {
            try {
                $rows = $this->reader->search($q);
            } catch (Invalid $e) {
                $error = $e->getMessage();
            }
        }

        return $this->render('search.html.twig', ['q' => $q, 'rows' => $rows, 'error' => $error]);
    }

    #[Route('/settings', name: 'settings', methods: ['GET'])]
    #[IsGranted('ROLE_USER')]
    public function settings(): Response
    {
        return $this->render('settings.html.twig', ['token' => null]);
    }

    #[Route('/settings/token', name: 'create_token', methods: ['POST'])]
    #[IsGranted('ROLE_USER')]
    public function createToken(): Response
    {
        $response = $this->render('settings.html.twig', ['token' => $this->social->createToken($this->me()->id)]);
        $response->headers->set('Cache-Control', 'no-store');

        return $response;
    }
}
