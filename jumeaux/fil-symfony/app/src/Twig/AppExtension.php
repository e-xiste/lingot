<?php

namespace App\Twig;

use App\Domain\Reader;
use App\Domain\Text;
use App\EventListener\CsrfListener;
use Symfony\Component\HttpFoundation\RequestStack;
use Symfony\Component\Security\Csrf\CsrfTokenManagerInterface;
use Twig\Attribute\AsTwigFilter;
use Twig\Attribute\AsTwigFunction;

final class AppExtension
{
    public function __construct(
        private readonly Reader $reader,
        private readonly CsrfTokenManagerInterface $tokens,
        private readonly RequestStack $requests,
    ) {
    }

    /** One CSRF token per page, however many forms it has. */
    #[AsTwigFunction('csrf')]
    public function csrf(): string
    {
        $attributes = $this->requests->getMainRequest()->attributes;
        if (!$attributes->has('_csrf')) {
            $attributes->set('_csrf', $this->tokens->getToken(CsrfListener::TOKEN_ID)->getValue());
        }

        return $attributes->get('_csrf');
    }

    #[AsTwigFunction('unread_count')]
    public function unreadCount(int $userId): int
    {
        return $this->reader->unreadCount($userId);
    }

    #[AsTwigFilter('instant')]
    public function instant(int|string $ts): string
    {
        return Text::instant((int) $ts);
    }
}
