<?php

namespace App\Twig;

use App\Infra\Text;
use Twig\Extension\AbstractExtension;
use Twig\TwigFilter;

final class AtlasExtension extends AbstractExtension
{
    public function getFilters(): array
    {
        return [
            new TwigFilter('n', [Text::class, 'int']),
            new TwigFilter('dec', [Text::class, 'dec']),
            new TwigFilter('abbr', [Text::class, 'abbr']),
            new TwigFilter('rawnum', [Text::class, 'raw']),
        ];
    }
}
