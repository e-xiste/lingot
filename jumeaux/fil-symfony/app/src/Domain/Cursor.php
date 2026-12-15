<?php

namespace App\Domain;

/** Opaque keyset cursor: the (created_at, id) of the last row shown. */
final class Cursor
{
    public static function encode(int $ts, int $id): string
    {
        return rtrim(strtr(base64_encode($ts.'.'.$id), '+/', '-_'), '=');
    }

    /** @return array{0: int, 1: int}|null */
    public static function decode(?string $cursor): ?array
    {
        if (null === $cursor || '' === $cursor) {
            return null;
        }
        $raw = base64_decode(strtr($cursor, '-_', '+/'), true);
        if (false === $raw || !preg_match('/^(-?\d{1,12})\.(\d{1,18})$/D', $raw, $m)) {
            throw new Invalid('Malformed cursor.');
        }

        return [(int) $m[1], (int) $m[2]];
    }

    public static function limit(?string $limit, int $default = 20): int
    {
        if (null === $limit) {
            return $default;
        }
        if (!preg_match('/^\d{1,3}$/D', $limit) || (int) $limit < 1 || (int) $limit > 100) {
            throw new Invalid('limit must be an integer from 1 to 100.');
        }

        return (int) $limit;
    }
}
