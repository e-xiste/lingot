<?php

namespace App\EventListener;

use App\Domain\Invalid;
use App\Domain\NotFound;
use Psr\Log\LoggerInterface;
use Symfony\Component\EventDispatcher\Attribute\AsEventListener;
use Symfony\Component\HttpFoundation\JsonResponse;
use Symfony\Component\HttpKernel\Event\ExceptionEvent;
use Symfony\Component\HttpKernel\Exception\BadRequestHttpException;
use Symfony\Component\HttpKernel\Exception\HttpExceptionInterface;
use Symfony\Component\HttpKernel\Exception\NotFoundHttpException;
use Symfony\Component\HttpKernel\KernelEvents;

/** Domain errors become HTTP errors; under /api every error has the JSON shape of annex B. */
#[AsEventListener(event: KernelEvents::EXCEPTION, priority: 0)]
final class ExceptionListener
{
    private const CODES = [400 => 'invalid', 401 => 'unauthorized', 403 => 'forbidden', 404 => 'not_found', 405 => 'method_not_allowed'];

    public function __construct(private readonly LoggerInterface $logger)
    {
    }

    public function __invoke(ExceptionEvent $event): void
    {
        $e = $event->getThrowable();
        if (!str_starts_with($event->getRequest()->getPathInfo(), '/api')) {
            if ($e instanceof NotFound) {
                $event->setThrowable(new NotFoundHttpException('Not found.', $e));
            } elseif ($e instanceof Invalid) {
                $event->setThrowable(new BadRequestHttpException($e->getMessage(), $e));
            }

            return;
        }
        $status = match (true) {
            $e instanceof Invalid => 400,
            $e instanceof NotFound => 404,
            $e instanceof HttpExceptionInterface => $e->getStatusCode(),
            default => 500,
        };
        if (500 === $status) {
            $this->logger->error($e->getMessage(), ['exception' => $e]);
        }
        $headers = $e instanceof HttpExceptionInterface ? $e->getHeaders() : [];
        $event->setResponse(new JsonResponse(['error' => ['code' => self::CODES[$status] ?? 'error']], $status, $headers));
    }
}
