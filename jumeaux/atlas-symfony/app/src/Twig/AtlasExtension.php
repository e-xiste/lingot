<?php

namespace App\Twig;

use App\Infra\Text;
use Twig\Extension\AbstractExtension;
use Twig\TwigFilter;
use Twig\TwigFunction;

final class AtlasExtension extends AbstractExtension
{
    public function getFunctions(): array
    {
        return [new TwigFunction('abbr_number', [self::class, 'abbrNumber'], ['is_safe' => ['html']])];
    }

    /** Nombre abrégé avec son infobulle (motif APG Tooltip). */
    public static function abbrNumber(int $n, string $id): string
    {
        $id = htmlspecialchars($id, \ENT_QUOTES);

        return '<span class="tip"><span class="abbr" tabindex="0" data-testid="abbr-number" data-value="'.$n.'" aria-describedby="'.$id.'">'.Text::abbr($n)
            .'</span><span class="tooltip" role="tooltip" id="'.$id.'" data-testid="abbr-tooltip">'.Text::int($n).'</span></span>';
    }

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
