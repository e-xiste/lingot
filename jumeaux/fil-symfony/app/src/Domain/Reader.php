<?php

namespace App\Domain;

use App\Db\Sql;

/**
 * Read queries. Every list is keyset-paginated on (created_at, id) and
 * fetches one row more than asked, to know whether a next page exists.
 * A post row joins its author and says whether the viewer likes it, so a
 * page of posts costs one query.
 */
final class Reader
{
    // :v is the viewer (0 for a visitor).
    private const POST = 'p.id, p.author_id, p.body, p.reply_to, p.reply_to_deleted, p.like_count, p.reply_count,
        extract(epoch from p.created_at)::bigint AS ts, u.handle, u.name,
        EXISTS (SELECT 1 FROM likes l WHERE l.user_id = :v AND l.post_id = p.id) AS liked';

    private const ACCOUNT = 'SELECT u.id, u.handle, u.name, u.post_count, u.follower_count, u.following_count,
        EXISTS (SELECT 1 FROM follows f WHERE f.follower_id = :v AND f.followee_id = u.id) AS is_followed FROM users u';

    public function __construct(private readonly Sql $sql)
    {
    }

    /** @return array{0: list<array>, 1: ?string} */
    public function feed(int $me, ?string $cursor, int $limit): array
    {
        $c = Cursor::decode($cursor);
        $where = $c ? 'AND (p.created_at, p.id) < (to_timestamp(:cts), :cid)' : '';
        // One index range per followed account (posts_author, index only),
        // merged to the first ids; then only those posts are read.
        $sql = 'WITH top AS (
                SELECT x.id, x.created_at FROM (
                    SELECT followee_id AS a FROM follows WHERE follower_id = :me UNION ALL SELECT :me2
                ) f
                CROSS JOIN LATERAL (
                    SELECT p.id, p.created_at FROM posts p WHERE p.author_id = f.a '.$where.'
                    ORDER BY p.created_at DESC, p.id DESC LIMIT :n
                ) x
                ORDER BY x.created_at DESC, x.id DESC LIMIT :n2
            )
            SELECT '.self::POST.' FROM top JOIN posts p ON p.id = top.id JOIN users u ON u.id = p.author_id
            ORDER BY top.created_at DESC, top.id DESC';

        return $this->page($sql, ['v' => $me, 'me' => $me, 'me2' => $me] + $this->cursorParams($c), $limit, true);
    }

    /** @return array{0: list<array>, 1: ?string} */
    public function userPosts(int $authorId, int $viewer, ?string $cursor, int $limit): array
    {
        $c = Cursor::decode($cursor);
        $where = $c ? 'AND (p.created_at, p.id) < (to_timestamp(:cts), :cid)' : '';
        $sql = 'SELECT '.self::POST.' FROM posts p JOIN users u ON u.id = p.author_id
            WHERE p.author_id = :a '.$where.' ORDER BY p.created_at DESC, p.id DESC LIMIT :n';

        return $this->page($sql, ['v' => $viewer, 'a' => $authorId] + $this->cursorParams($c), $limit);
    }

    /** @return array{0: list<array>, 1: ?string} */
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
        return $this->sql->row(
            'SELECT '.self::POST.' FROM posts p JOIN users u ON u.id = p.author_id WHERE p.id = :id',
            ['id' => $id, 'v' => $viewer],
        );
    }

    public function postExists(int $id): bool
    {
        return false !== $this->sql->one('SELECT 1 FROM posts WHERE id = ?', [$id]);
    }

    public function account(string $handle, int $viewer): ?array
    {
        return $this->sql->row(self::ACCOUNT.' WHERE u.handle = :h', ['h' => $handle, 'v' => $viewer]);
    }

    public function accountById(int $id, int $viewer): array
    {
        return $this->sql->row(self::ACCOUNT.' WHERE u.id = :id', ['id' => $id, 'v' => $viewer]);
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
        return (int) $this->sql->one('SELECT count(*) FROM notifications WHERE user_id = ? AND unread', [$me]);
    }

    /**
     * Spec 3.9: prefix of the handle, "_" and "%" taken literally, 20 at most.
     * A range on the "C" collation (code point order) is exactly the set of
     * handles with this prefix, and uses the index even with a generic plan.
     */
    public function search(mixed $q): array
    {
        $q = \is_string($q) ? mb_strtolower(trim($q)) : '';
        $len = mb_strlen($q);
        if ($len < 2 || $len > 15) {
            throw new Invalid('The search term must be 2 to 15 characters long.');
        }
        $upper = mb_substr($q, 0, -1).mb_chr(mb_ord(mb_substr($q, -1)) + 1);

        return $this->sql->all(
            'SELECT handle, name FROM users WHERE handle >= ? AND handle < ? ORDER BY handle LIMIT 20',
            [$q, $upper],
        );
    }

    private function cursorParams(?array $c): array
    {
        return $c ? ['cts' => $c[0], 'cid' => $c[1]] : [];
    }

    /** @return array{0: list<array>, 1: ?string} */
    private function page(string $sql, array $params, int $limit, bool $twoLimits = false): array
    {
        $params['n'] = $limit + 1;
        if ($twoLimits) {
            $params['n2'] = $limit + 1;
        }
        $rows = $this->sql->all($sql, $params);
        $next = null;
        if (\count($rows) > $limit) {
            array_pop($rows);
            $last = $rows[$limit - 1];
            $next = Cursor::encode((int) $last['ts'], (int) $last['id']);
        }

        return [$rows, $next];
    }
}
