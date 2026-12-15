<?php

namespace App\Domain;

use App\Message\WelcomeMail;
use App\Security\User;
use Doctrine\DBAL\Connection;
use Symfony\Component\Messenger\MessageBusInterface;
use Symfony\Component\PasswordHasher\Hasher\PasswordHasherFactoryInterface;

/**
 * Every write. Counters are updated in the same transaction as the row they
 * count, and only when an INSERT ... ON CONFLICT DO NOTHING or a DELETE
 * really changed a row: a repeated or concurrent request adds nothing more
 * (spec 3.8).
 */
final class Social
{
    public function __construct(
        private readonly Connection $db,
        private readonly MessageBusInterface $bus,
        private readonly PasswordHasherFactoryInterface $hashers,
    ) {
    }

    public function signup(mixed $email, mixed $password, mixed $handle, mixed $name): User
    {
        if (!\is_string($email) || !preg_match('/^[^\s@]+@[^\s@]+$/uD', $email) || \strlen($email) > 254) {
            throw new Invalid('Enter a valid e-mail address.');
        }
        if (!\is_string($password) || mb_strlen($password) < 8) {
            throw new Invalid('The password must be at least 8 characters long.');
        }
        if (!\is_string($handle) || !preg_match('/^[a-z0-9_]{3,15}$/D', $handle)) {
            throw new Invalid('The handle must be 3 to 15 characters among a-z, 0-9 and _.');
        }
        $name = Text::clean($name, 1, 50, 'The name');
        $emailLc = mb_strtolower($email);
        $this->assertFree($emailLc, $handle);

        $hash = $this->hashers->getPasswordHasher(User::class)->hash($password);

        return $this->db->transactional(function () use ($email, $emailLc, $hash, $handle, $name) {
            $id = $this->db->fetchOne(
                'INSERT INTO users (email, email_lc, password, handle, name) VALUES (?, ?, ?, ?, ?)
                 ON CONFLICT DO NOTHING RETURNING id',
                [$email, $emailLc, $hash, $handle, $name],
            );
            if (false === $id) {
                $this->assertFree($emailLc, $handle);
                throw new Invalid('This account already exists.');
            }
            // Same connection, same transaction: the account and its pending
            // e-mail are committed together.
            $this->bus->dispatch(new WelcomeMail($email, $handle));

            return new User((int) $id, $handle, $name);
        });
    }

    private function assertFree(string $emailLc, string $handle): void
    {
        $taken = $this->db->fetchAssociative(
            'SELECT bool_or(email_lc = ?) AS email, bool_or(handle = ?) AS handle FROM users WHERE email_lc = ? OR handle = ?',
            [$emailLc, $handle, $emailLc, $handle],
        );
        if ($taken['email']) {
            throw new Invalid('This e-mail address is already used.');
        }
        if ($taken['handle']) {
            throw new Invalid('This handle is already taken.');
        }
    }

    public function publish(int $me, mixed $body, ?int $replyTo = null): int
    {
        $body = Text::clean($body, 1, 280, 'The text');

        return $this->db->transactional(function () use ($me, $body, $replyTo) {
            $parentAuthor = null;
            if (null !== $replyTo) {
                // Locks the parent: a concurrent delete either waits for this
                // reply or makes this UPDATE find no row.
                $parentAuthor = $this->db->fetchOne(
                    'UPDATE posts SET reply_count = reply_count + 1 WHERE id = ? RETURNING author_id',
                    [$replyTo],
                );
                if (false === $parentAuthor) {
                    throw new NotFound('The original post does not exist.');
                }
            }
            $id = (int) $this->db->fetchOne(
                'INSERT INTO posts (author_id, reply_to, body) VALUES (?, ?, ?) RETURNING id',
                [$me, $replyTo, $body],
            );
            $this->db->executeStatement('UPDATE users SET post_count = post_count + 1 WHERE id = ?', [$me]);
            if (null !== $parentAuthor && (int) $parentAuthor !== $me) {
                $this->notify((int) $parentAuthor, 'reply', $me, $id);
            }

            return $id;
        });
    }

    /** Deleting the post of another account answers NotFound. */
    public function delete(int $me, int $id): void
    {
        $this->db->transactional(function () use ($me, $id) {
            $row = $this->db->fetchAssociative(
                'DELETE FROM posts WHERE id = ? AND author_id = ? RETURNING reply_to',
                [$id, $me],
            );
            if (false === $row) {
                throw new NotFound();
            }
            $this->db->executeStatement('DELETE FROM likes WHERE post_id = ?', [$id]);
            $this->db->executeStatement('DELETE FROM notifications WHERE post_id = ?', [$id]);
            $this->db->executeStatement(
                'UPDATE posts SET reply_to = NULL, reply_to_deleted = true WHERE reply_to = ?',
                [$id],
            );
            $this->db->executeStatement('UPDATE users SET post_count = post_count - 1 WHERE id = ?', [$me]);
            if (null !== $row['reply_to']) {
                $this->db->executeStatement(
                    'UPDATE posts SET reply_count = reply_count - 1 WHERE id = ?',
                    [$row['reply_to']],
                );
            }
        });
    }

    public function like(int $me, int $postId): void
    {
        $this->db->transactional(function () use ($me, $postId) {
            $inserted = $this->db->executeStatement(
                'INSERT INTO likes (user_id, post_id) SELECT ?, id FROM posts WHERE id = ? ON CONFLICT DO NOTHING',
                [$me, $postId],
            );
            if (1 !== $inserted) {
                if (false === $this->db->fetchOne('SELECT 1 FROM posts WHERE id = ?', [$postId])) {
                    throw new NotFound();
                }

                return;
            }
            $author = $this->db->fetchOne('UPDATE posts SET like_count = like_count + 1 WHERE id = ? RETURNING author_id', [$postId]);
            if (false === $author) {
                throw new NotFound(); // deleted meanwhile: the like is rolled back
            }
            if ((int) $author !== $me) {
                $this->notify((int) $author, 'like', $me, $postId);
            }
        });
    }

    public function unlike(int $me, int $postId): void
    {
        $this->db->transactional(function () use ($me, $postId) {
            if (false === $this->db->fetchOne('SELECT 1 FROM posts WHERE id = ?', [$postId])) {
                throw new NotFound();
            }
            if (1 === $this->db->executeStatement('DELETE FROM likes WHERE user_id = ? AND post_id = ?', [$me, $postId])) {
                $this->db->executeStatement('UPDATE posts SET like_count = like_count - 1 WHERE id = ?', [$postId]);
                $this->db->executeStatement(
                    "DELETE FROM notifications WHERE kind = 'like' AND actor_id = ? AND post_id = ?",
                    [$me, $postId],
                );
            }
        });
    }

    public function follow(int $me, int $other): void
    {
        if ($me === $other) {
            throw new Invalid('You cannot follow yourself.');
        }
        $this->db->transactional(function () use ($me, $other) {
            $inserted = $this->db->executeStatement(
                'INSERT INTO follows (follower_id, followee_id) VALUES (?, ?) ON CONFLICT DO NOTHING',
                [$me, $other],
            );
            if (1 === $inserted) {
                $this->bumpFollowCounters($me, $other, 1);
                $this->notify($other, 'follow', $me, null);
            }
        });
    }

    public function unfollow(int $me, int $other): void
    {
        if ($me === $other) {
            return;
        }
        $this->db->transactional(function () use ($me, $other) {
            if (1 === $this->db->executeStatement('DELETE FROM follows WHERE follower_id = ? AND followee_id = ?', [$me, $other])) {
                $this->bumpFollowCounters($me, $other, -1);
                $this->db->executeStatement(
                    "DELETE FROM notifications WHERE kind = 'follow' AND actor_id = ? AND user_id = ?",
                    [$me, $other],
                );
            }
        });
    }

    // One statement for both rows: the rows are locked in index order, so
    // two accounts following each other at the same time cannot deadlock.
    private function bumpFollowCounters(int $follower, int $followee, int $d): void
    {
        $this->db->executeStatement(
            'UPDATE users SET
                following_count = following_count + CASE WHEN id = :a THEN :d ELSE 0 END,
                follower_count = follower_count + CASE WHEN id = :b THEN :d ELSE 0 END
             WHERE id IN (:a, :b)',
            ['a' => $follower, 'b' => $followee, 'd' => $d],
        );
    }

    public function markAllRead(int $me): void
    {
        $this->db->executeStatement('UPDATE notifications SET unread = false WHERE user_id = ? AND unread', [$me]);
    }

    public function createToken(int $me): string
    {
        $token = rtrim(strtr(base64_encode(random_bytes(32)), '+/', '-_'), '=');
        $this->db->executeStatement(
            'INSERT INTO api_tokens (token_hash, user_id) VALUES (?, ?)',
            [hash('sha256', $token, true), $me],
            [\Doctrine\DBAL\ParameterType::BINARY, \Doctrine\DBAL\ParameterType::INTEGER],
        );

        return $token;
    }

    private function notify(int $to, string $kind, int $actor, ?int $postId): void
    {
        $this->db->executeStatement(
            'INSERT INTO notifications (user_id, kind, actor_id, post_id) VALUES (?, ?, ?, ?)',
            [$to, $kind, $actor, $postId],
        );
    }
}
