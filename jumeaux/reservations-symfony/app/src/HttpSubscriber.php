<?php

namespace App;

use Doctrine\DBAL\Connection;
use Doctrine\DBAL\Exception\ConnectionException;
use Symfony\Component\EventDispatcher\EventSubscriberInterface;
use Symfony\Component\HttpFoundation\Cookie;
use Symfony\Component\HttpFoundation\JsonResponse;
use Symfony\Component\HttpFoundation\RedirectResponse;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpKernel\Event\ExceptionEvent;
use Symfony\Component\HttpKernel\Event\ResponseEvent;
use Symfony\Component\HttpKernel\Exception\HttpExceptionInterface;
use Symfony\Component\HttpKernel\KernelEvents;
use Twig\Environment;

/** Traduit les refus en réponses (JSON pour l'API, page pour le reste) et pose le cookie CSRF. */
final class HttpSubscriber implements EventSubscriberInterface
{
    private const CODES = [400 => 'invalid', 401 => 'unauthorized', 403 => 'forbidden', 404 => 'not_found', 405 => 'method_not_allowed', 413 => 'invalid'];

    public function __construct(private readonly Environment $twig, private readonly Auth $auth, private readonly Connection $db)
    {
    }

    public static function getSubscribedEvents(): array
    {
        return [KernelEvents::EXCEPTION => 'onException', KernelEvents::RESPONSE => 'onResponse'];
    }

    public function onResponse(ResponseEvent $e): void
    {
        $c = $e->getRequest()->attributes->get('_csrf_new');
        if (null !== $c) {
            $e->getResponse()->headers->setCookie(Cookie::create('csrf', $c, 0, '/', null, false, true, false, Cookie::SAMESITE_LAX));
        }
    }

    public function onException(ExceptionEvent $e): void
    {
        $x = $e->getThrowable();
        $r = $e->getRequest();
        if ($x instanceof ConnectionException) {
            $this->db->close(); // le worker rouvrira la connexion à la requête suivante
        }
        $path = $r->getPathInfo();
        if (str_starts_with($path, '/api/') || str_starts_with($path, '/_test/')) {
            if ($x instanceof DomainError) {
                $e->setResponse(self::json($x->errorCode));
            } elseif ($x instanceof HttpExceptionInterface) {
                $e->setResponse(new JsonResponse(['error' => ['code' => self::CODES[$x->getStatusCode()] ?? 'error']], $x->getStatusCode()));
            } else {
                $e->setResponse(new JsonResponse(['error' => ['code' => 'internal']], 500));
            }

            return;
        }
        if ($x instanceof LoginRequired) {
            $e->setResponse(new RedirectResponse('/login'));

            return;
        }
        $status = $x instanceof DomainError ? DomainError::STATUS[$x->errorCode] : ($x instanceof HttpExceptionInterface ? $x->getStatusCode() : null);
        if (null === $status || $status >= 500) {
            return;
        }
        $text = $x instanceof DomainError ? $x->text() : (DomainError::TEXT[self::CODES[$status] ?? ''] ?? 'Erreur '.$status.'.');
        try {
            $user = $this->auth->user($r);
            $html = $this->twig->render('error.html.twig', ['error' => $text, 'user' => $user, 'csrf' => $this->auth->csrfToken($r)]);
        } catch (\Throwable) {
            return;
        }
        $e->setResponse(new Response($html, $status));
    }

    public static function json(string $code): JsonResponse
    {
        return new JsonResponse(['error' => ['code' => $code]], DomainError::STATUS[$code]);
    }
}
