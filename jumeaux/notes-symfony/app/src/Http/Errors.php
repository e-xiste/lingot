<?php

namespace App\Http;

use App\Domain\DomainError;
use Symfony\Component\EventDispatcher\Attribute\AsEventListener;
use Symfony\Component\HttpFoundation\JsonResponse;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpKernel\Event\ExceptionEvent;
use Symfony\Component\HttpKernel\Exception\HttpExceptionInterface;
use Symfony\Component\HttpKernel\KernelEvents;
use Twig\Environment;

/** Turns refusals into responses: JSON errors for /api, short HTML pages otherwise. */
final class Errors
{
    private const STATUS = ['invalid' => 400, 'not_found' => 404, 'forbidden' => 403, 'conflict' => 409, 'unauthorized' => 401];

    public function __construct(private readonly Environment $twig)
    {
    }

    #[AsEventListener(event: KernelEvents::EXCEPTION)]
    public function onException(ExceptionEvent $event): void
    {
        $e = $event->getThrowable();
        $api = str_starts_with($event->getRequest()->getPathInfo(), '/api/');
        if ($e instanceof DomainError) {
            $code = $e->reason;
        } elseif ($e instanceof HttpExceptionInterface) {
            $code = match ($e->getStatusCode()) {
                404 => 'not_found',
                403 => 'forbidden',
                401 => 'unauthorized',
                409 => 'conflict',
                405 => 'method_not_allowed',
                default => 'invalid',
            };
            if (!$api && !\in_array($e->getStatusCode(), [400, 403, 404, 405], true)) {
                return;
            }
        } else {
            return;
        }
        $status = self::STATUS[$code] ?? 405;
        if ($api) {
            $event->setResponse(new JsonResponse(['error' => ['code' => $code]], $status));

            return;
        }
        $html = $this->twig->render('error.html.twig', [
            'status' => $status,
            'message' => $e instanceof DomainError ? $e->getMessage() : Response::$statusTexts[$status] ?? 'Error',
            'me' => $event->getRequest()->attributes->get('_me'),
        ]);
        $event->setResponse(new Response($html, $status));
    }
}
