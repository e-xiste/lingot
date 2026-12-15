<?php

namespace App;

use Twig\Extension\AbstractExtension;
use Twig\TwigFilter;

final class AppExtension extends AbstractExtension
{
    public function getFilters(): array
    {
        return [
            new TwigFilter('money', Fmt::money(...)),
            new TwigFilter('instant', Fmt::instant(...)),
            new TwigFilter('day', Fmt::date(...)),
            new TwigFilter('human', static fn (int $t): string => gmdate('d/m/Y H:i', $t)),
        ];
    }
}
