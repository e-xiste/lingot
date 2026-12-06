<?php

namespace App\Service;

/**
 * Opaque pagination cursor: the (due, id) of the last task of a page.
 */
final class TaskCursor
{
    public function __construct(public readonly ?string $due, public readonly int $id)
    {
    }

    public function encode(): string
    {
        return rtrim(strtr(base64_encode(($this->due ?? '-').'.'.$this->id), '+/', '-_'), '=');
    }

    /**
     * @throws \InvalidArgumentException when the value is not a cursor produced by encode()
     */
    public static function decode(string $value): self
    {
        $raw = base64_decode(strtr($value, '-_', '+/'), true);
        if (false === $raw || !preg_match('/^(-|\d{4}-\d{2}-\d{2})\.([1-9]\d{0,17})$/', $raw, $m)) {
            throw new \InvalidArgumentException('Invalid cursor.');
        }
        if ('-' !== $m[1] && null === Validation::date($m[1])) {
            throw new \InvalidArgumentException('Invalid cursor.');
        }

        return new self('-' === $m[1] ? null : $m[1], (int) $m[2]);
    }
}
