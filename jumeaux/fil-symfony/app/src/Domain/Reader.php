<?php

namespace App\Domain;

use Doctrine\DBAL\Connection;

/**
 * Read queries. Every list is keyset-paginated on (created_at, id) and
 * fetches one row more than asked, to know whether a next page exists.
 * A post row joins its author and says whether the viewer likes it, so a
 * page of posts costs one query.
 */
final class Reader
{
    private const POST = 'p.id, p.author_id, p.body, p.reply_to, p.reply_to_deleted, p.like_count, p.reply_count,
        extract(epoch from p.created_at)::bigint AS ts, u.handle, u.name,
        EXISTS (SELECT 1 FROM likes l WHERE l.user_id = :v AND l.post_id = p.id) AS liked';

    public function __construct(private readonly Connection $db)
    {
    }

    /** @return array{0: list<array>, 1: ?string} */
    public function feed(int $me, ?string $cursor, int $limit): array
    {
        $c = Cursor::decode($cursor);
        $where = $c ? 'AND (p.created_at, p.id) < (to_timestamp(:cts), :cid)' : '';
        // One index range per followed account (posts_author), then a merge:
        // the cost follows the number of accounts followed, not the posts.
        $sql = 'SELECT '.self::POST.' FROM (
                SELECT followee_id AS a FROM follows WHERE follower_id = :v UNION ALL SELECT :v
            ) f
            CROSS JOIN LATERAL (
                SELECT * FROM posts p WHERE p.author_id = f.a '.$where.'
                ORDER BY p.created_at DESC, p.id DESC LIMIT :n
            ) p
            JOIN users u ON u.id = p.author_id
            ORDER BY p.created_at DESC, p.id DESC LIMIT :n';

        return $this->page($sql, ['v' => $me] + $this->cursorParams($c), $limit);
    }

    /** @return list<array> */
    public function userPosts(int $authorId, int $viewer, ?string $cursor, int $limit): array
    {
        $c = Cursor::decode($cursor);
        $where = $c ? 'AND (p.created_at, p.id) < (to_timestamp(:cts), :cid)' : '';
        $sql = 'SELECT '.self::POST.' FROM posts p JOIN users u ON u.id = p.author_id
            WHERE p.author_id = :a '.$where.' ORDER BY p.created_at DESC, p.id DESC LIMIT :n';

        return $this->page($sql, ['v' => $viewer, 'a' => $authorId] + $this->cursorParams($c), $limit);
    }

    public function replies(int $postId, int $viewer, ?string $cursor, int $limit): array
    {
        $c = Cursor::decode($cursor);
        $where = $c ? 'AND (p.created_at, p.id) > (to_timestamp(:cts), :cid)' : '';
        $sql = 'SELECT '.self::POST.' FROM posts p JOIN users u ON u.id = p.author_id
            WHERE p.reply_to = :r '.$where.' ORDER BY p.created_at, p.id LIMIT :n';

        return $this->page($sql, ['v' => $viewer, 'r' => $postId] + $this->cursorParams($c), $limit);
    }

    public function post(int $id, int $viewer): ?array
    {
        $row = $this->db->fetchAssociative(
            'SELECT '.self::POST.' FROM posts p JOIN users u ON u.id = p.author_id WHERE p.id = :id',
            ['id' => $id, 'v' => $viewer],
        );

        return false === $row ? null : $row;
    }

    public function account(string $handle, int $viewer): ?array
    {
        $row = $this->db->fetchAssociative(
            'SELECT u.id, u.handle, u.name, u.post_count, u.follower_count, u.following_count,
                EXISTS (SELECT 1 FROM follows f WHERE f.follower_id = :v AND f.followee_id = u.id) AS is_followed
             FROM users u WHERE u.handle = :h',
            ['h' => $handle, 'v' => $viewer],
        );

        return false === $row ? null : $row;
    }

    public function accountById(int $id, int $viewer): array
    {
        return $this->db->fetchAssociative(
            'SELECT u.id, u.handle, u.name, u.post_count, u.follower_count, u.following_count,
                EXISTS (SELECT 1 FROM follows f WHERE f.follower_id = :v AND f.followee_id = u.id) AS is_followed
             FROM users u WHERE u.id = :id',
            ['id' => $id, 'v' => $viewer],
        );
    }

    /** $side: "followers" (who follows the user) or "following" (whom the user follows). */
    public function follows(int $userId, string $side, ?string $cursor, int $limit): array
    {
        [$mine, $other] = 'followers' === $side ? ['followee_id', 'follower_id'] : ['follower_id', 'followee_id'];
        $c = Cursor::decode($cursor);
        $where = $c ? 'AND (f.created_at, f.id) < (to_timestamp(:cts), :cid)' : '';
        $sql = "SELECT u.handle, u.name, f.id, extract(epoch from f.created_at)::bigint AS ts
            FROM follows f JOIN users u ON u.id = f.$other
            WHERE f.$mine = :u $where ORDER BY f.created_at DESC, f.id DESC LIMIT :n";

        return $this->page($sql, ['u' => $userId] + $this->cursorParams($c), $limit);
    }

    public function notifications(int $me, ?string $cursor, int $limit): array
    {
        $c = Cursor::decode($cursor);
        $where = $c ? 'AND (n.created_at, n.id) < (to_timestamp(:cts), :cid)' : '';
        $sql = "SELECT n.id, n.kind, n.post_id, n.unread, extract(epoch from n.created_at)::bigint AS ts, u.handle, u.name
            FROM notifications n JOIN users u ON u.id = n.actor_id
            WHERE n.user_id = :u $where ORDER BY n.created_at DESC, n.id DESC LIMIT :n";

        return $this->page($sql, ['u' => $me] + $this->cursorParams($c), $limit);
    }

    public function unreadCount(int $me): int
    {
        return (int) $this->db->fetchOne('SELECT count(*) FROM notifications WHERE user_id = ? AND unread', [$me]);
    }

    /** Spec 3.9: prefix of the handle, "_" and "%" taken literally, 20 at most. */
    public function search(mixed $q): array
    {
        $q = \is_string($q) ? mb_strtolower(trim($q)) : '';
        $len = mb_strlen($q);
        if ($len < 2 || $len > 15) {
            throw new Invalid('The search term must be 2 to 15 characters long.');
        }
        $like = addcslashes($q, '\\%_').'%';

        return $this->db->fetchAllAssociative(
            'SELECT handle, name FROM users WHERE handle LIKE ? ORDER BY handle LIMIT 20',
            [$like],
        );
    }

    private function cursorParams(?array $c): array
    {
        return $c ? ['cts' => $c[0], 'cid' => $c[1]] : [];
    }

    /** @return array{0: list<array>, 1: ?string} */
    private function page(string $sql, array $params, int $limit): array
    {
        $rows = $this->db->fetchAllAssociative($sql, $params + ['n' => $limit + 1]);
        $next = null;
        if (\count($rows) > $limit) {
            array_pop($rows);
            $last = $rows[$limit - 1];
            $next = Cursor::encode((int) $last['ts'], (int) $last['id']);
        }

        return [$rows, $next];
    }
}
