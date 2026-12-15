<?php

namespace App\Domain;

/** Spec 3.1: line endings normalized, outer blanks removed, length in code points. */
final class Text
{
    public static function clean(mixed $text, int $min, int $max, string $what): string
    {
        if (!\is_string($text) || !mb_check_encoding($text, 'UTF-8')) {
            throw new Invalid($what.' is required.');
        }
        $text = trim(str_replace(["\r\n", "\r"], "\n", $text), " \t\n");
        $len = mb_strlen($text, 'UTF-8');
        if ($len < $min || $len > $max) {
            throw new Invalid(\sprintf('%s must be %d to %d characters long.', $what, $min, $max));
        }

        return $text;
    }

    public static function instant(int $ts): string
    {
        return gmdate('Y-m-d\TH:i:s\Z', $ts);
    }
}
