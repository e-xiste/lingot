<?php

namespace App\EventListener;

use Symfony\Bundle\SecurityBundle\Security;
use Symfony\Component\DependencyInjection\Attribute\Autowire;
use Symfony\Component\EventDispatcher\Attribute\AsEventListener;
use Symfony\Component\HttpKernel\Event\ExceptionEvent;
use Symfony\Component\HttpKernel\Event\TerminateEvent;
use Symfony\Component\HttpKernel\KernelEvents;

/**
 * Operations log: one line per write request (POST) and per error response, in
 * var/log/requests.log, after the response is sent. Form values are not logged.
 */
final class RequestLogListener
{
    public function __construct(
        private readonly Security $security,
        #[Autowire('%kernel.logs_dir%/requests.log')] private readonly string $file,
    ) {
    }

    #[AsEventListener(event: KernelEvents::EXCEPTION, priority: 128)]
    public function onException(ExceptionEvent $event): void
    {
        $event->getRequest()->attributes->set('_log_reason', substr($event->getThrowable()->getMessage(), 0, 200));
    }

    #[AsEventListener(event: KernelEvents::TERMINATE)]
    public function onTerminate(TerminateEvent $event): void
    {
        $request = $event->getRequest();
        $status = $event->getResponse()->getStatusCode();
        if ('POST' !== $request->getMethod() && $status < 400) {
            return;
        }
        $user = $this->security->getUser();
        $line = \sprintf(
            "%s %s %s %d user=%s fields=%s %s\n",
            gmdate('H:i:s'),
            $request->getMethod(),
            $request->getRequestUri(),
            $status,
            $user ? $user->getUserIdentifier() : '-',
            implode(',', array_keys($request->request->all())),
            (string) $request->attributes->get('_log_reason', ''),
        );
        @file_put_contents($this->file, $line, \FILE_APPEND);
    }
}
