<?php

namespace App\Domain;

/** Text rules of section 3.1 of the specification. */
final class Text
{
    /** Normalizes line endings and trims spaces, tabs and line feeds. */
    public static function clean(mixed $value, string $field): string
    {
        if (!\is_string($value) || !mb_check_encoding($value, 'UTF-8') || str_contains($value, "\0")) {
            throw DomainError::invalid(\sprintf('%s is not valid text.', ucfirst($field)));
        }

        return trim(str_replace(["\r\n", "\r"], "\n", $value), " \t\n");
    }

    public static function length(string $s): int
    {
        return mb_strlen($s, 'UTF-8');
    }

    public static function lower(string $s): string
    {
        return mb_convert_case($s, \MB_CASE_LOWER_SIMPLE, 'UTF-8');
    }

    /** Cleans a text and checks that its length is between $min and $max. */
    public static function field(mixed $value, string $field, int $min, int $max): string
    {
        $s = self::clean($value, $field);
        $n = self::length($s);
        if ($n < $min || $n > $max) {
            throw DomainError::invalid(0 === $min
                ? \sprintf('%s must be at most %d characters.', ucfirst($field), $max)
                : \sprintf('%s must be %d to %d characters.', ucfirst($field), $min, $max));
        }

        return $s;
    }

    public static function keyword(mixed $value): string
    {
        if (!\is_string($value)) {
            throw DomainError::invalid('A keyword must be text.');
        }
        $w = self::lower(self::clean($value, 'keyword'));
        if (!preg_match('/^[\p{L}\p{Nd}_-]{1,30}$/u', $w)) {
            throw DomainError::invalid('A keyword has 1 to 30 letters, digits, "-" or "_".');
        }

        return $w;
    }

    /** @return list<string> keywords, lower case, without duplicates, at most 10 */
    public static function keywords(mixed $value): array
    {
        if (!\is_array($value) || !array_is_list($value)) {
            throw DomainError::invalid('Keywords must be a list.');
        }
        $words = [];
        foreach ($value as $v) {
            $words[self::keyword($v)] = true;
        }
        if (\count($words) > 10) {
            throw DomainError::invalid('A note has at most 10 keywords.');
        }
        $words = array_map('strval', array_keys($words));
        sort($words, \SORT_STRING);

        return $words;
    }

    /** A date AAAA-MM-JJ, or null for an empty value. */
    public static function date(mixed $value): ?string
    {
        if (null === $value || '' === $value) {
            return null;
        }
        if (!\is_string($value) || !preg_match('/^(\d{4})-(\d{2})-(\d{2})$/', $value, $m)
            || !checkdate((int) $m[2], (int) $m[3], (int) $m[1]) || '0000' === $m[1]) {
            throw DomainError::invalid('The date must be written YYYY-MM-DD.');
        }

        return $value;
    }

    /** The current instant, at the second. */
    public static function now(): string
    {
        return gmdate('Y-m-d\TH:i:s\Z');
    }

    /** Converts a PostgreSQL timestamptz (session in UTC) to an instant. */
    public static function instant(string $pg): string
    {
        return substr($pg, 0, 10).'T'.substr($pg, 11, 8).'Z';
    }
}
