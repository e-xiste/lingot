<?php

namespace App;

final class Fmt
{
    public static function instant(int $t): string
    {
        return gmdate('Y-m-d\TH:i:s\Z', $t);
    }

    public static function date(int $t): string
    {
        return gmdate('Y-m-d', $t);
    }

    public static function money(int $cents): string
    {
        return intdiv($cents, 100).','.sprintf('%02d', $cents % 100).' €';
    }

    public static function parseInstant(mixed $s): ?int
    {
        if (!\is_string($s) || !preg_match('/^(\d{4})-(\d\d)-(\d\d)T(\d\d):(\d\d):(\d\d)Z$/D', $s, $m)) {
            return null;
        }
        if (!checkdate((int) $m[2], (int) $m[3], (int) $m[1]) || $m[4] > 23 || $m[5] > 59 || $m[6] > 59) {
            return null;
        }

        return gmmktime((int) $m[4], (int) $m[5], (int) $m[6], (int) $m[2], (int) $m[3], (int) $m[1]);
    }

    /** Date AAAA-MM-JJ vers l'instant de son minuit UTC. */
    public static function parseDate(mixed $s): ?int
    {
        if (!\is_string($s) || !preg_match('/^(\d{4})-(\d\d)-(\d\d)$/D', $s, $m) || !checkdate((int) $m[2], (int) $m[3], (int) $m[1])) {
            return null;
        }

        return gmmktime(0, 0, 0, (int) $m[2], (int) $m[3], (int) $m[1]);
    }

    public static function parseInt(mixed $s): ?int
    {
        return \is_string($s) && preg_match('/^\d{1,15}$/D', $s) ? (int) $s : null;
    }

    public static function b64(string $s): string
    {
        return rtrim(strtr(base64_encode($s), '+/', '-_'), '=');
    }

    public static function unb64(string $s): ?string
    {
        if (!preg_match('/^[A-Za-z0-9_-]+$/D', $s)) {
            return null;
        }
        $r = base64_decode(strtr($s, '-_', '+/'), true);

        return false === $r ? null : $r;
    }

    public static function today(int $now): int
    {
        return $now - $now % 86400;
    }
}
