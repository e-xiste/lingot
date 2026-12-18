<?php

namespace App\Infra;

use Symfony\Component\HttpFoundation\Cookie;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;

/**
 * Identité du navigateur (cookie HttpOnly « atlas_owner ») et protection CSRF :
 * jeton = HMAC(secret, identité), plus refus des requêtes d'une autre origine.
 */
final class Csrf
{
    public const COOKIE = 'atlas_owner';

    public function __construct(private readonly string $secret)
    {
    }

    public function owner(Request $request): ?string
    {
        $v = $request->cookies->get(self::COOKIE);

        return \is_string($v) && 1 === preg_match('/^[A-Za-z0-9_-]{43}$/', $v) ? $v : null;
    }

    /** Identité existante, ou nouvelle identité à poser par cookie sur la réponse. */
    public function ensureOwner(Request $request): string
    {
        $owner = $this->owner($request);
        if (null === $owner) {
            $owner = rtrim(strtr(base64_encode(random_bytes(32)), '+/', '-_'), '=');
            $request->attributes->set('_new_owner', $owner);
        }

        return $owner;
    }

    public function attachCookie(Request $request, Response $response): Response
    {
        $new = $request->attributes->get('_new_owner');
        if (\is_string($new)) {
            $response->headers->setCookie(Cookie::create(self::COOKIE, $new, time() + 400 * 86400, '/', null, $request->isSecure(), true, false, Cookie::SAMESITE_LAX));
        }

        return $response;
    }

    public function ownerKey(string $owner): string
    {
        return hash('sha256', $owner);
    }

    public function token(string $owner): string
    {
        return hash_hmac('sha256', 'csrf|'.$owner, $this->secret);
    }

    public function sameOrigin(Request $request): bool
    {
        $site = $request->headers->get('Sec-Fetch-Site');
        if (null !== $site && !\in_array($site, ['same-origin', 'none'], true)) {
            return false;
        }
        $origin = $request->headers->get('Origin');
        if (null !== $origin && $origin !== $request->getSchemeAndHttpHost()) {
            return false;
        }

        return true;
    }

    /** Requête d'écriture valable : même origine, identité connue, jeton correct. */
    public function check(Request $request): ?string
    {
        $owner = $this->owner($request);
        $token = $request->request->get('_token');
        if (!$this->sameOrigin($request) || null === $owner || !\is_string($token) || !hash_equals($this->token($owner), $token)) {
            return null;
        }

        return $owner;
    }
}
