<?php

namespace App\Service;

use App\Entity\Task;

/**
 * Input rules shared by the HTML forms and the JSON API.
 */
final class Validation
{
    public const TITLE_MAX = 200;
    public const TAG_MAX = 50;
    public const LIST_NAME_MAX = 200;
    public const TAGS_PER_TASK = 20;
    public const PASSWORD_MIN = 8;

    /** Returns the trimmed title, or null when it is empty or longer than 200 characters. */
    public static function title(mixed $value): ?string
    {
        return self::text($value, self::TITLE_MAX);
    }

    public static function listName(mixed $value): ?string
    {
        return self::text($value, self::LIST_NAME_MAX);
    }

    public static function tagName(mixed $value): ?string
    {
        return self::text($value, self::TAG_MAX);
    }

    public static function priority(mixed $value): ?string
    {
        return \is_string($value) && \in_array($value, Task::PRIORITIES, true) ? $value : null;
    }

    /** Returns the date as YYYY-MM-DD, or null when it is not a valid calendar date. */
    public static function date(mixed $value): ?string
    {
        if (!\is_string($value) || !preg_match('/^(\d{4})-(\d{2})-(\d{2})$/', $value, $m)) {
            return null;
        }

        return checkdate((int) $m[2], (int) $m[3], (int) $m[1]) ? $value : null;
    }

    public static function email(mixed $value): ?string
    {
        if (!\is_string($value)) {
            return null;
        }
        // Any "local@domain" without spaces or control characters, accents included
        // (internationalized addresses). Case is kept; comparisons ignore it.
        $email = trim($value);
        if (\strlen($email) > 254 || !mb_check_encoding($email, 'UTF-8') || !preg_match('/^[^\s@\p{Cc}]+@[^\s@\p{Cc}]+$/u', $email)) {
            return null;
        }

        return $email;
    }

    private static function text(mixed $value, int $max): ?string
    {
        if (!\is_string($value) || !mb_check_encoding($value, 'UTF-8')) {
            return null;
        }
        $value = trim($value);
        $len = mb_strlen($value);

        return $len >= 1 && $len <= $max ? $value : null;
    }
}
