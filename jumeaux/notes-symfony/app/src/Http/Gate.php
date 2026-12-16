<?php

namespace App\Http;

use App\Domain\Accounts;
use Symfony\Component\EventDispatcher\Attribute\AsEventListener;
use Symfony\Component\HttpFoundation\JsonResponse;
use Symfony\Component\HttpFoundation\RedirectResponse;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpKernel\Event\RequestEvent;
use Symfony\Component\HttpKernel\KernelEvents;

/**
 * Runs before routing: finds the user (session cookie or API token), sends anonymous visitors to /login,
 * and checks CSRF on every form (Origin / Sec-Fetch-Site, plus the session token once logged in).
 */
final class Gate
{
    public const COOKIE = 'sid';
    private const PUBLIC = ['/login' => true, '/signup' => true];

    public function __construct(private readonly Accounts $accounts)
    {
    }

    #[AsEventListener(event: KernelEvents::REQUEST, priority: 64)]
    public function onRequest(RequestEvent $event): void
    {
        if (!$event->isMainRequest()) {
            return;
        }
        $request = $event->getRequest();
        $path = $request->getPathInfo();

        if (str_starts_with($path, '/api/')) {
            $user = null;
            if (preg_match('/^Bearer +(\S+)$/', (string) $request->headers->get('Authorization'), $m)) {
                $user = $this->accounts->apiUser($m[1]);
            }
            if (null === $user) {
                $event->setResponse(new JsonResponse(['error' => ['code' => 'unauthorized']], 401));

                return;
            }
            $request->attributes->set('_me', $user);

            return;
        }

        $post = 'GET' !== $request->getMethod() && 'HEAD' !== $request->getMethod();
        if ($post && !$this->sameOrigin($request)) {
            $event->setResponse(new Response('Cross-site request refused.', 403));

            return;
        }
        $sid = $request->cookies->get(self::COOKIE);
        $user = \is_string($sid) && '' !== $sid ? $this->accounts->sessionUser($sid) : null;
        if (null === $user) {
            if (!isset(self::PUBLIC[$path])) {
                $event->setResponse(new RedirectResponse('/login', $post ? 303 : 302));
            }

            return;
        }
        $request->attributes->set('_me', $user);
        if ($post && !isset(self::PUBLIC[$path])) {
            $max = self::iniBytes((string) \ini_get('post_max_size'));
            if ($max > 0 && (int) $request->server->get('CONTENT_LENGTH') > $max) {
                $event->setResponse(new Response('The request is too large: a file can have at most 2 MiB.', 413));

                return;
            }
            if (!hash_equals($user->csrf, (string) $request->request->get('_csrf'))) {
                $event->setResponse(new Response('The form expired: reload the page and submit it again.', 403));
            }
        }
    }

    private function sameOrigin(\Symfony\Component\HttpFoundation\Request $request): bool
    {
        $site = $request->headers->get('Sec-Fetch-Site');
        if (null !== $site && 'same-origin' !== $site && 'none' !== $site) {
            return false;
        }
        $origin = $request->headers->get('Origin');
        if (null === $origin) {
            return true;
        }
        $parts = parse_url($origin);
        if (!\is_array($parts) || !isset($parts['host'])) {
            return false;
        }
        $host = $parts['host'].(isset($parts['port']) ? ':'.$parts['port'] : '');

        return strtolower($host) === strtolower($request->getHttpHost());
    }

    private static function iniBytes(string $v): int
    {
        $n = (int) $v;

        return match (strtolower(substr($v, -1))) {
            'g' => $n << 30,
            'm' => $n << 20,
            'k' => $n << 10,
            default => $n,
        };
    }
}
