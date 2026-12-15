<?php

namespace App\EventListener;

use Symfony\Component\EventDispatcher\Attribute\AsEventListener;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpKernel\Event\RequestEvent;
use Symfony\Component\HttpKernel\KernelEvents;
use Symfony\Component\Security\Csrf\CsrfToken;
use Symfony\Component\Security\Csrf\CsrfTokenManagerInterface;

/**
 * Every form POST (login and logout included) needs either the session token
 * of the page or a same-origin browser header. The JSON API is excluded: it
 * authenticates with a bearer token, which a browser never sends by itself.
 * Runs before the firewall (priority 8), so a refused request changes nothing.
 */
#[AsEventListener(event: KernelEvents::REQUEST, priority: 16)]
final class CsrfListener
{
    public const TOKEN_ID = 'fil';

    public function __construct(private readonly CsrfTokenManagerInterface $tokens)
    {
    }

    public function __invoke(RequestEvent $event): void
    {
        if (!$event->isMainRequest()) {
            return;
        }
        $request = $event->getRequest();
        $path = $request->getPathInfo();
        if (str_starts_with($path, '/api/') || '/api' === $path) {
            return;
        }
        if ($request->isMethodSafe()) {
            if ('/logout' === $path) {
                $event->setResponse(new Response('Use the logout button.', 405, ['Allow' => 'POST']));
            }

            return;
        }

        $token = $request->request->get('_token');
        if (\is_string($token) && $this->tokens->isTokenValid(new CsrfToken(self::TOKEN_ID, $token))) {
            return;
        }
        $origin = $request->headers->get('Origin');
        if (null !== $origin && $origin === $request->getSchemeAndHttpHost()) {
            return;
        }
        if (null === $origin && 'same-origin' === $request->headers->get('Sec-Fetch-Site')) {
            return;
        }
        $event->setResponse(new Response('Refused: missing or invalid CSRF token.', 403, ['Content-Type' => 'text/plain']));
    }
}
