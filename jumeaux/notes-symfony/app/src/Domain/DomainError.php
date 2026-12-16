<?php

namespace App\Domain;

/** A refused action. $reason is the API error code: invalid, not_found, forbidden or conflict. */
final class DomainError extends \RuntimeException
{
    public function __construct(public readonly string $reason, string $message = '')
    {
        parent::__construct('' !== $message ? $message : $reason);
    }

    public static function invalid(string $message): self
    {
        return new self('invalid', $message);
    }

    public static function notFound(): self
    {
        return new self('not_found', 'Not found.');
    }

    public static function forbidden(): self
    {
        return new self('forbidden', 'Your role does not allow this.');
    }
}
