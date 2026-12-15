<?php

namespace App\Controller;

use App\Fmt;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpKernel\Attribute\AsController;
use Symfony\Component\HttpKernel\Exception\NotFoundHttpException;
use Symfony\Component\Routing\Attribute\Route;

#[AsController]
final class AdminController extends Web
{
    private const ID = ['id' => '\d{1,15}'];

    #[Route('/admin/services', methods: ['GET', 'POST'])]
    public function services(Request $r): Response
    {
        $this->need($r, 'admin');
        $error = null;
        $in = [];
        if ($r->isMethod('POST')) {
            $this->csrf($r);
            [$error, $s, $in] = $this->serviceInput($r);
            if (null === $error) {
                $this->db->executeStatement('INSERT INTO services (name, duration_min, price_cents) VALUES (?, ?, ?)', $s);

                return $this->to('/admin/services');
            }
        }

        return $this->page($r, 'admin_services.html.twig', [
            'error' => $error, 'in' => $in,
            'services' => $this->db->fetchAllAssociative('SELECT id, name, duration_min, price_cents, active FROM services ORDER BY name COLLATE "C", id'),
        ]);
    }

    #[Route('/admin/services/{id}', methods: ['GET', 'POST'], requirements: self::ID)]
    public function service(Request $r, int $id): Response
    {
        $this->need($r, 'admin');
        $svc = $this->db->fetchAssociative('SELECT id, name, duration_min AS duration, price_cents AS price FROM services WHERE id = ?', [$id]) ?: throw new NotFoundHttpException();
        $error = null;
        if ($r->isMethod('POST')) {
            $this->csrf($r);
            [$error, $s, $in] = $this->serviceInput($r);
            if (null === $error) {
                $this->db->executeStatement('UPDATE services SET name = ?, duration_min = ?, price_cents = ? WHERE id = ?', [...$s, $id]);

                return $this->to('/admin/services');
            }
            $svc = $in + $svc;
        }

        return $this->page($r, 'admin_service.html.twig', ['error' => $error, 'svc' => $svc]);
    }

    #[Route('/admin/services/{id}/toggle', methods: ['POST'], requirements: self::ID)]
    public function toggleService(Request $r, int $id): Response
    {
        $this->need($r, 'admin');
        $this->csrf($r);
        $this->db->executeStatement('UPDATE services SET active = NOT active WHERE id = ?', [$id]);

        return $this->to('/admin/services');
    }

    /** @return array{0:?string,1:array,2:array} erreur, valeurs validées, saisie brute */
    private function serviceInput(Request $r): array
    {
        $in = ['name' => trim((string) $r->request->get('name', '')), 'duration' => trim((string) $r->request->get('duration', '')), 'price' => trim((string) $r->request->get('price_cents', ''))];
        $d = Fmt::parseInt($in['duration']);
        $p = Fmt::parseInt($in['price']);
        $error = match (true) {
            !mb_check_encoding($in['name'], 'UTF-8') || mb_strlen($in['name']) < 1 || mb_strlen($in['name']) > 100 => 'Le nom doit compter de 1 à 100 caractères.',
            null === $d || $d < 15 || $d > 240 || 0 !== $d % 15 => 'La durée est un multiple de 15, de 15 à 240 minutes.',
            null === $p || $p > 1000000 => 'Le prix est un entier de 0 à 1 000 000 centimes.',
            default => null,
        };

        return [$error, [$in['name'], $d, $p], $in];
    }

    #[Route('/admin/codes', methods: ['GET', 'POST'])]
    public function codes(Request $r): Response
    {
        $this->need($r, 'admin');
        $error = null;
        $in = [];
        if ($r->isMethod('POST')) {
            $this->csrf($r);
            foreach (['code', 'percent', 'valid_until', 'max_uses'] as $k) {
                $in[$k] = trim((string) $r->request->get($k, ''));
            }
            $pc = Fmt::parseInt($in['percent']);
            $max = Fmt::parseInt($in['max_uses']);
            $error = match (true) {
                !preg_match('/^[A-Z0-9]{3,20}$/D', $in['code']) => 'Le code compte 3 à 20 caractères parmi A-Z et 0-9.',
                null === $pc || $pc < 1 || $pc > 100 => 'Le pourcentage est un entier de 1 à 100.',
                '' !== $in['valid_until'] && null === Fmt::parseDate($in['valid_until']) => 'La date limite est invalide.',
                '' !== $in['max_uses'] && (null === $max || $max > 2000000000) => 'Le nombre maximal d\'utilisations est invalide.',
                default => null,
            };
            if (null === $error) {
                $n = $this->db->executeStatement(
                    'INSERT INTO codes (code, percent, valid_until, max_uses) VALUES (?, ?, ?::date, ?) ON CONFLICT (code) DO NOTHING',
                    [$in['code'], $pc, '' === $in['valid_until'] ? null : $in['valid_until'], '' === $in['max_uses'] ? null : $max],
                );
                if ($n > 0) {
                    return $this->to('/admin/codes');
                }
                $error = 'Ce code existe déjà.';
            }
        }

        return $this->page($r, 'admin_codes.html.twig', [
            'error' => $error, 'in' => $in,
            'codes' => $this->db->fetchAllAssociative('SELECT id, code, percent, valid_until, max_uses, active, uses FROM codes ORDER BY code COLLATE "C"'),
        ]);
    }

    #[Route('/admin/codes/{id}/toggle', methods: ['POST'], requirements: self::ID)]
    public function toggleCode(Request $r, int $id): Response
    {
        $this->need($r, 'admin');
        $this->csrf($r);
        $this->db->executeStatement('UPDATE codes SET active = NOT active WHERE id = ?', [$id]);

        return $this->to('/admin/codes');
    }

    #[Route('/admin/stats', methods: ['GET'])]
    public function stats(Request $r): Response
    {
        $this->need($r, 'admin');
        $today = Fmt::date($this->clock->now());
        $fromIn = (string) $r->query->get('from', '') ?: $today;
        $toIn = (string) $r->query->get('to', '') ?: $today;
        $from = Fmt::parseDate($fromIn);
        $to = Fmt::parseDate($toIn);
        $v = ['from' => $fromIn, 'to' => $toIn, 'n' => 0, 'revenue' => 0, 'discounts' => 0, 'average' => 0];
        if (null === $from || null === $to || $from > $to || $to - $from > 365 * 86400) {
            return $this->page($r, 'admin_stats.html.twig', $v + ['error' => 'Période invalide.']);
        }
        [$n, $rev, $disc] = $this->db->fetchNumeric(
            "SELECT count(*), coalesce(sum(total_cents), 0), coalesce(sum(discount_cents), 0) FROM bookings WHERE status = 'confirmed' AND start_at >= ? AND start_at < ?",
            [$from, $to + 86400],
        );
        $v = ['n' => $n, 'revenue' => (int) $rev, 'discounts' => (int) $disc, 'average' => $n > 0 ? intdiv(2 * $rev + $n, 2 * $n) : 0] + $v;

        return $this->page($r, 'admin_stats.html.twig', $v);
    }
}
