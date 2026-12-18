<?php

namespace App\Infra;

/** Règles 3.1 : normalisation, longueur, formatage français. */
final class Text
{
    /** Retire les blancs de début et de fin ; null si la valeur n'est pas une chaîne UTF-8 valide. */
    public static function clean(mixed $v): ?string
    {
        if (null === $v) {
            return '';
        }
        if (!\is_string($v) || !mb_check_encoding($v, 'UTF-8')) {
            return null;
        }
        $v = str_replace(["\r\n", "\r"], "\n", $v);

        return trim($v, " \t\n");
    }

    public static function len(string $v): int
    {
        return mb_strlen($v, 'UTF-8');
    }

    public static function int(int|float $n): string
    {
        return number_format($n, 0, ',', "\u{202F}");
    }

    public static function dec(float $n, int $d): string
    {
        return number_format($n, $d, ',', "\u{202F}");
    }

    public static function abbr(int|float $n): string
    {
        $a = abs($n);
        foreach ([[1e9, 'Md'], [1e6, 'M'], [1e3, 'k']] as [$div, $unit]) {
            if ($a >= $div) {
                $v = round($n / $div, 1);

                return rtrim(rtrim(number_format($v, 1, ',', "\u{202F}"), '0'), ',')."\u{00A0}".$unit;
            }
        }

        return self::int($n);
    }

    /** Représentation brute la plus courte d'un nombre décimal (comme JSON). */
    public static function raw(float $n): string
    {
        return json_encode($n);
    }
}
