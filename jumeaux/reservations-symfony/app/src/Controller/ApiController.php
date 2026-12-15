<?php

namespace App\Controller;

use App\Auth;
use App\Bookings;
use App\Clock;
use App\DomainError;
use App\Fmt;
use Doctrine\DBAL\Connection;
use Symfony\Component\HttpFoundation\JsonResponse;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpKernel\Attribute\AsController;
use Symfony\Component\Routing\Attribute\Route;

#[AsController]
#[Route('/api')]
final class ApiController
{
    private const ID = ['id' => '\d{1,15}'];

    public function __construct(
        private readonly Connection $db,
        private readonly Auth $auth,
        private readonly Clock $clock,
        private readonly Bookings $bookings,
    ) {
    }

    #[Route('/services', methods: ['GET'])]
    public function services(Request $r): JsonResponse
    {
        $this->auth->apiUser($r);
        $limit = $this->limit($r);
        $w = '';
        $p = [];
        if (null !== $cursor = $r->query->get('cursor')) {
            $c = json_decode(Fmt::unb64($cursor) ?? '', true);
            if (!\is_array($c) || 2 !== \count($c) || !\is_string($c[0] ?? null) || !\is_int($c[1] ?? null)) {
                throw new DomainError('invalid');
            }
            $w = ' AND (name COLLATE "C", id) > (?, ?)';
            $p = $c;
        }
        $p[] = $limit + 1;
        $rows = $this->db->fetchAllAssociative('SELECT id, name, duration_min, price_cents FROM services WHERE active'.$w.' ORDER BY name COLLATE "C", id LIMIT ?', $p);
        $next = null;
        if (\count($rows) > $limit) {
            array_pop($rows);
            $next = Fmt::b64(json_encode([$rows[$limit - 1]['name'], $rows[$limit - 1]['id']]));
        }

        return self::ok(['rows' => $rows, 'next_cursor' => $next]);
    }

    #[Route('/services/{id}/slots', methods: ['GET'], requirements: self::ID)]
    public function slots(Request $r, int $id): JsonResponse
    {
        $this->auth->apiUser($r);
        $day = Fmt::parseDate($r->query->get('date'));
        $staffId = Fmt::parseInt($r->query->get('staff_id'));
        // Prestation et membre du personnel vérifiés en un seul aller-retour.
        $row = $this->db->fetchNumeric(
            "SELECT duration_min, EXISTS (SELECT 1 FROM users WHERE id = ? AND role = 'staff') FROM services WHERE id = ? AND active",
            [$staffId ?? 0, $id],
        ) ?: throw new DomainError('not_found');
        $now = $this->clock->now();
        if (null === $day || null === $staffId || !$row[1] || !$this->bookings->dayInWindow($day, $now)) {
            throw new DomainError('invalid');
        }

        return self::ok(['slots' => array_map(Fmt::instant(...), $this->bookings->slots($row[0], $staffId, $day, $now))]);
    }

    #[Route('/bookings', methods: ['GET'])]
    public function list(Request $r): JsonResponse
    {
        $u = $this->auth->apiUser($r);
        $limit = $this->limit($r);
        $status = $r->query->get('status');
        $status = '' === $status ? null : $status; // « status= » vide vaut absent, comme sur les pages
        $q = (string) $r->query->get('q', '');
        if ((null !== $status && !\in_array($status, Web::STATUSES, true)) || mb_strlen($q) > 100 || !mb_check_encoding($q, 'UTF-8')) {
            throw new DomainError('invalid');
        }
        [$rows, $next] = $this->bookings->list('client' === $u['role'] ? $u['id'] : null, $status, $q, $r->query->get('cursor'), $limit);

        return self::ok(['rows' => array_map(Bookings::json(...), $rows), 'next_cursor' => $next]);
    }

    #[Route('/bookings', methods: ['POST'])]
    public function create(Request $r): JsonResponse
    {
        $u = $this->auth->apiUser($r);
        if ('client' !== $u['role']) {
            throw new DomainError('forbidden');
        }
        $in = json_decode($r->getContent(), true);
        $start = Fmt::parseInstant($in['start'] ?? null);
        if (!\is_array($in) || !\is_int($in['service_id'] ?? null) || !\is_int($in['staff_id'] ?? null) || null === $start
            || !(null === ($in['code'] ?? null) || \is_string($in['code']))) {
            throw new DomainError('invalid');
        }
        $svc = $this->bookings->activeService($in['service_id']) ?? throw new DomainError('invalid');
        $id = $this->bookings->create($u, $svc, $in['staff_id'], $start, $in['code'] ?? null);

        return self::ok(Bookings::json($this->bookings->find($id, $u)), 201);
    }

    #[Route('/bookings/{id}', methods: ['GET'], requirements: self::ID)]
    public function show(Request $r, int $id): JsonResponse
    {
        return self::ok(Bookings::json($this->bookings->find($id, $this->auth->apiUser($r)) ?? throw new DomainError('not_found')));
    }

    #[Route('/bookings/{id}/{action}', methods: ['POST'], requirements: self::ID + ['action' => 'confirm|cancel'])]
    public function act(Request $r, int $id, string $action): JsonResponse
    {
        $u = $this->auth->apiUser($r);
        $this->bookings->$action($id, $u);

        return self::ok(Bookings::json($this->bookings->find($id, $u)));
    }

    private function limit(Request $r): int
    {
        $in = $r->query->get('limit');
        $limit = null === $in ? 50 : Fmt::parseInt($in);
        if (null === $limit || $limit < 1 || $limit > 100) {
            throw new DomainError('invalid');
        }

        return $limit;
    }

    private static function ok(array $data, int $status = 200): JsonResponse
    {
        return new JsonResponse(json_encode($data, \JSON_UNESCAPED_UNICODE | \JSON_UNESCAPED_SLASHES), $status, [], true);
    }
}
