<?php

namespace App\Controller;

use App\Auth;
use App\Bookings;
use App\Clock;
use App\DomainError;
use App\LoginRequired;
use Doctrine\DBAL\Connection;
use Symfony\Component\HttpFoundation\RedirectResponse;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpKernel\Exception\AccessDeniedHttpException;
use Twig\Environment;

abstract class Web
{
    public const STATUSES = ['pending', 'confirmed', 'cancelled'];

    public function __construct(
        protected readonly Connection $db,
        protected readonly Auth $auth,
        protected readonly Clock $clock,
        protected readonly Bookings $bookings,
        protected readonly Environment $twig,
    ) {
    }

    protected function page(Request $r, string $tpl, array $v = [], int $status = 200): Response
    {
        $v += ['error' => null, 'user' => $this->auth->user($r), 'csrf' => $this->auth->csrfToken($r)];

        return new Response($this->twig->render($tpl, $v), $status);
    }

    /** L'utilisateur connecté, s'il a l'un des rôles demandés. */
    protected function need(Request $r, string ...$roles): array
    {
        $u = $this->auth->user($r) ?? throw new LoginRequired();
        if ($roles && !\in_array($u['role'], $roles, true)) {
            throw new AccessDeniedHttpException();
        }

        return $u;
    }

    protected function csrf(Request $r): void
    {
        if (!$this->auth->csrfOk($r)) {
            throw new AccessDeniedHttpException('csrf');
        }
    }

    protected function to(string $url): RedirectResponse
    {
        return new RedirectResponse($url);
    }

    /** Variables d'une liste de réservations paginée (annexe A.4). */
    protected function listing(Request $r, ?int $clientId, bool $search): array
    {
        $status = $r->query->get('status', '');
        $q = $search ? (string) $r->query->get('q', '') : '';
        $cursor = $r->query->get('cursor');
        $v = ['rows' => [], 'next' => null, 'status' => $status, 'q' => $q];
        if (('' !== $status && !\in_array($status, self::STATUSES, true)) || mb_strlen($q) > 100 || !mb_check_encoding($q, 'UTF-8')) {
            return $v + ['error' => 'Filtre invalide.'];
        }
        try {
            [$v['rows'], $next] = $this->bookings->list($clientId, '' === $status ? null : $status, $q, '' === $cursor ? null : $cursor, 50);
        } catch (DomainError) {
            return $v + ['error' => 'Curseur invalide.'];
        }
        if (null !== $next) {
            $v['next'] = '?'.http_build_query(array_filter(['status' => $status, 'q' => $q], static fn ($x) => '' !== $x) + ['cursor' => $next]);
        }

        return $v;
    }
}
