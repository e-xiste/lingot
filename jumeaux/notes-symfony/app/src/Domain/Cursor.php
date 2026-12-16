<?php

namespace App\Domain;

/** Opaque, signed keyset cursors: a cursor the application did not produce is refused. */
final class Cursor
{
    public function __construct(private readonly string $secret)
    {
    }

    public function encode(string $kind, array $values): string
    {
        $payload = rtrim(strtr(base64_encode(json_encode($values, \JSON_UNESCAPED_SLASHES)), '+/', '-_'), '=');

        return $payload.'.'.$this->sign($kind, $payload);
    }

    /** @return list<mixed>|null null when no cursor is given */
    public function decode(string $kind, ?string $cursor, int $size): ?array
    {
        if (null === $cursor || '' === $cursor) {
            return null;
        }
        $parts = explode('.', $cursor);
        if (2 !== \count($parts) || !hash_equals($this->sign($kind, $parts[0]), $parts[1])) {
            throw DomainError::invalid('The cursor is not valid.');
        }
        $values = json_decode((string) base64_decode(strtr($parts[0], '-_', '+/'), true), true);
        if (!\is_array($values) || !array_is_list($values) || \count($values) !== $size) {
            throw DomainError::invalid('The cursor is not valid.');
        }

        return $values;
    }

    private function sign(string $kind, string $payload): string
    {
        return rtrim(strtr(base64_encode(substr(hash_hmac('sha256', $kind.'|'.$payload, $this->secret, true), 0, 16)), '+/', '-_'), '=');
    }
}
