<?php

namespace App\Http;

use App\Service\TaskCursor;
use Symfony\Component\HttpFoundation\InputBag;

/**
 * The query parameters of a task listing: done, tag_id, cursor.
 */
final class TaskFilter
{
    private function __construct(
        public readonly ?bool $done,
        public readonly ?int $tagId,
        public readonly ?TaskCursor $cursor,
    ) {
    }

    /**
     * @throws \InvalidArgumentException on a malformed parameter
     */
    public static function fromQuery(InputBag $query): self
    {
        $done = $query->get('done');
        $done = match ($done) {
            null, '' => null,
            'true' => true,
            'false' => false,
            default => throw new \InvalidArgumentException('done must be true or false.'),
        };
        $tag = $query->get('tag_id');
        if (null === $tag || '' === $tag) {
            $tag = null;
        } elseif (\is_string($tag) && preg_match('/^[1-9]\d{0,17}$/', $tag)) {
            $tag = (int) $tag;
        } else {
            throw new \InvalidArgumentException('tag_id must be an integer.');
        }
        $cursor = $query->get('cursor');
        $cursor = (null === $cursor || '' === $cursor) ? null : TaskCursor::decode((string) $cursor);

        return new self($done, $tag, $cursor);
    }

    /**
     * Query parameters that reproduce this filter, with another cursor.
     *
     * @return array<string, string>
     */
    public function params(?TaskCursor $cursor = null): array
    {
        $p = [];
        if (null !== $this->done) {
            $p['done'] = $this->done ? 'true' : 'false';
        }
        if (null !== $this->tagId) {
            $p['tag_id'] = (string) $this->tagId;
        }
        if (null !== $cursor) {
            $p['cursor'] = $cursor->encode();
        }

        return $p;
    }
}
