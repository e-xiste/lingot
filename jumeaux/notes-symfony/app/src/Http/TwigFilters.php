<?php

namespace App\Http;

use App\Domain\Text;
use Twig\Attribute\AsTwigFilter;

final class TwigFilters
{
    #[AsTwigFilter('instant')]
    public static function instant(string $pg): string
    {
        return Text::instant($pg);
    }
}
