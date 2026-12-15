<?php

namespace App\Twig;

use App\Domain\Reader;
use App\Domain\Text;
use Twig\Attribute\AsTwigFilter;
use Twig\Attribute\AsTwigFunction;

final class AppExtension
{
    public function __construct(private readonly Reader $reader)
    {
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
