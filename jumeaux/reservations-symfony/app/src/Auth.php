<?php

namespace App;

use Doctrine\DBAL\Connection;
use Symfony\Component\HttpFoundation\Cookie;
use Symfony\Component\HttpFoundation\Request;

/** Sessions en base (cookie HttpOnly), jetons d'API, jetons CSRF, mots de passe. */
final class Auth
{
    private const COST = 10;

    public function __construct(private readonly Connection $db, private readonly string $secret)
    {
    }

    /** @return array{id:int,name:string,role:string,email:string}|null */
    public function user(Request $r): ?array
    {
        if ($r->attributes->has('_user')) {
            return $r->attributes->get('_user');
        }
        $u = null;
        $sid = $r->cookies->get('sid');
        if (\is_string($sid) && '' !== $sid) {
            $u = $this->db->fetchAssociative('SELECT u.id, u.name, u.role, u.email FROM sessions s JOIN users u ON u.id = s.user_id WHERE s.id = ?', [hash('sha256', $sid)]) ?: null;
        }
        $r->attributes->set('_user', $u);

        return $u;
    }

    public function apiUser(Request $r): array
    {
        $h = $r->headers->get('Authorization', '');
        if (preg_match('/^Bearer ([A-Za-z0-9_-]{20,100})$/D', $h, $m)) {
            $u = $this->db->fetchAssociative('SELECT u.id, u.name, u.role, u.email FROM api_tokens t JOIN users u ON u.id = t.user_id WHERE t.token = ?', [hash('sha256', $m[1])]);
            if ($u) {
                return $u;
            }
        }
        throw new DomainError('unauthorized');
    }

    public function open(int $userId): Cookie
    {
        $sid = Fmt::b64(random_bytes(32));
        $this->db->executeStatement('INSERT INTO sessions (id, user_id) VALUES (?, ?)', [hash('sha256', $sid), $userId]);

        return Cookie::create('sid', $sid, 0, '/', null, false, true, false, Cookie::SAMESITE_LAX);
    }

    public function close(Request $r): void
    {
        $sid = $r->cookies->get('sid');
        if (\is_string($sid) && '' !== $sid) {
            $this->db->executeStatement('DELETE FROM sessions WHERE id = ?', [hash('sha256', $sid)]);
        }
    }

    public function newApiToken(int $userId): string
    {
        $t = Fmt::b64(random_bytes(32));
        $this->db->executeStatement('INSERT INTO api_tokens (token, user_id) VALUES (?, ?)', [hash('sha256', $t), $userId]);

        return $t;
    }

    /** Jeton CSRF : HMAC du cookie « csrf » (posé au besoin) lié à la session courante. */
    public function csrfToken(Request $r): string
    {
        $c = $r->attributes->get('_csrf') ?? $r->cookies->get('csrf');
        if (!\is_string($c) || !preg_match('/^[A-Za-z0-9_-]{32}$/D', $c)) {
            $c = Fmt::b64(random_bytes(24));
            $r->attributes->set('_csrf_new', $c);
        }
        $r->attributes->set('_csrf', $c);

        return $this->sign($c, $r);
    }

    public function csrfOk(Request $r): bool
    {
        $c = $r->cookies->get('csrf');
        $t = $r->request->get('_csrf');

        return \is_string($c) && \is_string($t) && '' !== $c && hash_equals($this->sign($c, $r), $t);
    }

    private function sign(string $c, Request $r): string
    {
        return substr(hash_hmac('sha256', $c.'|'.$r->cookies->get('sid', ''), $this->secret), 0, 32);
    }

    public static function hash(string $password): string
    {
        return password_hash(self::prep($password), \PASSWORD_BCRYPT, ['cost' => self::COST]);
    }

    public static function verify(string $password, string $hash): bool
    {
        return password_verify(self::prep($password), $hash);
    }

    /** Vérification à blanc pour un compte inconnu : le temps de réponse ne dit pas si l'adresse existe. */
    public static function verifyNothing(string $password): void
    {
        static $dummy;
        password_verify(self::prep($password), $dummy ??= self::hash(bin2hex(random_bytes(8))));
    }

    public static function needsRehash(string $hash): bool
    {
        return password_needs_rehash($hash, \PASSWORD_BCRYPT, ['cost' => self::COST]);
    }

    /** bcrypt tronque à 72 octets et refuse l'octet nul : au-delà, on condense d'abord. */
    private static function prep(string $p): string
    {
        return \strlen($p) > 72 || str_contains($p, "\0") ? base64_encode(hash('sha256', $p, true)) : $p;
    }
}
