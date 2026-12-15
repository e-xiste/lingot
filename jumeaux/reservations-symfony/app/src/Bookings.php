<?php

namespace App;

use Doctrine\DBAL\Connection;

/** Règles métier des réservations : créneaux, création, transitions, listes. */
final class Bookings
{
    private const DAY = 86400;
    private const OPEN = 32400;   // 09:00
    private const CLOSE = 64800;  // 18:00
    private const WINDOW = 60 * self::DAY;

    // %s : la sous-requête qui choisit, trie et limite les réservations ; les jointures ne portent que sur ses lignes.
    private const SELECT = 'SELECT b.id, b.status, b.cancel_reason, b.service_id, s.name AS service_name,
            b.staff_id, st.name AS staff_name, b.client_id, c.name AS client_name, b.start_at, b.end_at,
            b.duration_min, b.price_cents, co.code, b.discount_percent, b.discount_cents, b.total_cents,
            (SELECT count(*) FROM attachments a WHERE a.booking_id = b.id) AS attachment_count
        FROM %s b
        JOIN services s ON s.id = b.service_id
        JOIN users st ON st.id = b.staff_id
        JOIN users c ON c.id = b.client_id
        LEFT JOIN codes co ON co.id = b.code_id';

    public function __construct(private readonly Connection $db, private readonly Clock $clock, private readonly Outbox $outbox)
    {
    }

    public function activeService(int $id): ?array
    {
        return $this->db->fetchAssociative('SELECT id, name, duration_min, price_cents FROM services WHERE id = ? AND active', [$id]) ?: null;
    }

    public function staff(int $id): ?array
    {
        return $this->db->fetchAssociative("SELECT id, name FROM users WHERE id = ? AND role = 'staff'", [$id]) ?: null;
    }

    /** @return list<array{id:int,name:string}> */
    public function allStaff(): array
    {
        return $this->db->fetchAllAssociative("SELECT id, name FROM users WHERE role = 'staff' ORDER BY id");
    }

    public function dayInWindow(int $day, int $now): bool
    {
        $today = Fmt::today($now);

        return $day >= $today && $day <= $today + self::WINDOW;
    }

    /** Débuts des créneaux libres d'un jour (minuit UTC), dans l'ordre du temps. @return list<int> */
    public function slots(int $durationMin, int $staffId, int $day, int $now): array
    {
        $busy = $this->db->fetchAllNumeric(
            "SELECT start_at, end_at FROM bookings WHERE staff_id = ? AND status IN ('pending', 'confirmed') AND start_at >= ? AND start_at < ? ORDER BY start_at",
            [$staffId, $day, $day + self::DAY],
        );
        $d = $durationMin * 60;
        $free = [];
        for ($t = $day + self::OPEN, $last = $day + self::CLOSE - $d; $t <= $last; $t += 900) {
            if ($t <= $now) {
                continue;
            }
            foreach ($busy as [$s, $e]) {
                if ($s < $t + $d && $e > $t) {
                    continue 2;
                }
            }
            $free[] = $t;
        }

        return $free;
    }

    /** Conditions 1 à 4 de la section 3.4. */
    public function startOk(int $start, int $durationMin, int $now): bool
    {
        $sod = $start % self::DAY;

        return 0 === $sod % 900 && $sod >= self::OPEN && $sod + $durationMin * 60 <= self::CLOSE
            && $start > $now && $start - $sod <= Fmt::today($now) + self::WINDOW;
    }

    /** Crée une réservation ; rend son identifiant. La prestation est active (vérifié par l'appelant). */
    public function create(array $client, array $svc, int $staffId, int $start, ?string $code): int
    {
        $now = $this->clock->now();
        if (!$this->staff($staffId) || !$this->startOk($start, $svc['duration_min'], $now)) {
            throw new DomainError('invalid');
        }
        $code = null === $code ? '' : strtoupper(trim($code));
        $end = $start + $svc['duration_min'] * 60;

        return $this->db->transactional(function (Connection $db) use ($client, $svc, $staffId, $start, $end, $code, $now) {
            // Un verrou par membre du personnel met en file les créations concurrentes : vérifier puis insérer est alors sûr.
            $db->executeStatement('SELECT pg_advisory_xact_lock(?)', [$staffId]);
            $taken = $db->fetchOne(
                "SELECT 1 FROM bookings WHERE staff_id = ? AND status IN ('pending', 'confirmed') AND start_at < ? AND start_at > ? AND end_at > ? LIMIT 1",
                [$staffId, $end, $start - 4 * 3600, $start],
            );
            if ($taken) {
                throw new DomainError('slot_taken');
            }
            $codeId = null;
            $percent = $discount = 0;
            if ('' !== $code) {
                // Incrément atomique : le maximum d'utilisations tient sous concurrence.
                $c = $db->fetchAssociative(
                    'UPDATE codes SET uses = uses + 1 WHERE code = ? AND active AND (valid_until IS NULL OR valid_until >= ?::date)
                        AND (max_uses IS NULL OR uses < max_uses) RETURNING id, percent',
                    [$code, Fmt::date($now)],
                );
                if (!$c) {
                    throw new DomainError('invalid_code');
                }
                $codeId = $c['id'];
                $percent = $c['percent'];
                $discount = intdiv($svc['price_cents'] * $percent + 50, 100);
            }
            $total = $svc['price_cents'] - $discount;
            $id = (int) $db->fetchOne(
                "INSERT INTO bookings (client_id, staff_id, service_id, start_at, end_at, duration_min, price_cents, code_id, discount_percent, discount_cents, total_cents, status, created_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'pending', ?) RETURNING id",
                [$client['id'], $staffId, $svc['id'], $start, $end, $svc['duration_min'], $svc['price_cents'], $codeId, $percent, $discount, $total, $now],
            );
            $this->outbox->send('booking_created', $client['email'], $id, 'Réservation enregistrée',
                'Votre réservation « '.$svc['name'].' » du '.Fmt::instant($start).' est enregistrée. Total : '.Fmt::money($total).'.', $now);

            return $id;
        });
    }

    public function confirm(int $id, array $user): void
    {
        $this->transition($id, $user, function (array $b, int $now) {
            if ('pending' !== $b['status']) {
                throw new DomainError('invalid_state');
            }
            $this->db->executeStatement("UPDATE bookings SET status = 'confirmed' WHERE id = ?", [$b['id']]);
            $this->outbox->send('booking_confirmed', $b['email'], $b['id'], 'Réservation confirmée',
                'Votre réservation « '.$b['service_name'].' » du '.Fmt::instant($b['start_at']).' est confirmée.', $now);
        });
    }

    public function cancel(int $id, array $user): void
    {
        $this->transition($id, $user, function (array $b, int $now) use ($user) {
            if ('cancelled' === $b['status']) {
                throw new DomainError('invalid_state');
            }
            if (!self::canCancel($b, $user, $now)) {
                throw new DomainError('too_late');
            }
            $reason = 'client' === $user['role'] ? 'client' : 'staff';
            $this->db->executeStatement("UPDATE bookings SET status = 'cancelled', cancel_reason = ? WHERE id = ?", [$reason, $b['id']]);
            $this->outbox->send('booking_cancelled', $b['email'], $b['id'], 'Réservation annulée',
                'Votre réservation « '.$b['service_name'].' » du '.Fmt::instant($b['start_at']).' est annulée. Motif : '.$reason, $now);
        });
    }

    /** L'annulation est-elle permise maintenant (état et délai) ? */
    public static function canCancel(array $b, array $user, int $now): bool
    {
        if ('cancelled' === $b['status']) {
            return false;
        }

        return 'client' === $user['role'] ? $now <= $b['start_at'] - self::DAY : $now < $b['start_at'];
    }

    private function transition(int $id, array $user, \Closure $do): void
    {
        $this->db->transactional(function (Connection $db) use ($id, $user, $do) {
            $b = $db->fetchAssociative(
                'SELECT b.id, b.client_id, b.status, b.start_at, s.name AS service_name, u.email
                 FROM bookings b JOIN services s ON s.id = b.service_id JOIN users u ON u.id = b.client_id
                 WHERE b.id = ? FOR UPDATE OF b',
                [$id],
            );
            if (!$b || ('client' === $user['role'] && $b['client_id'] !== $user['id'])) {
                throw new DomainError('not_found');
            }
            $do($b, $this->clock->now());
        });
    }

    /** La réservation, si l'utilisateur a le droit de la voir. */
    public function find(int $id, array $user): ?array
    {
        $b = $this->db->fetchAssociative(sprintf(self::SELECT, 'bookings').' WHERE b.id = ?', [$id]);

        return $b && ('client' !== $user['role'] || $b['client_id'] === $user['id']) ? $b : null;
    }

    /**
     * Liste triée par début puis identifiant, paginée par curseur.
     *
     * @return array{0:list<array>,1:?string} les lignes et le curseur suivant
     */
    public function list(?int $clientId, ?string $status, string $q, ?string $cursor, int $limit): array
    {
        $w = [];
        $p = [];
        $from = 'bookings';
        if ('' !== $q) {
            $like = '%'.addcslashes($q, '\\%_').'%';
            $services = $this->db->fetchFirstColumn('SELECT id FROM services WHERE name ILIKE ?', [$like]);
            $clients = $this->db->fetchFirstColumn('SELECT id FROM users WHERE name ILIKE ? LIMIT 501', [$like]);
            if (!$services && !$clients) {
                return [[], null];
            }
            if (\count($clients) > 500) {
                // Nom fréquent : le parcours dans l'ordre s'arrête vite ; le nom se lit ligne à ligne par la clé primaire.
                $w[] = '((SELECT u.name FROM users u WHERE u.id = bookings.client_id) ILIKE ? OR service_id = ANY(?::bigint[]))';
                array_push($p, $like, '{'.implode(',', $services).'}');
            } elseif ($services) {
                // Une prestation au moins : ses réservations sont denses, le parcours dans l'ordre reste court.
                $w[] = '(service_id = ANY(?::bigint[]) OR client_id = ANY(?::bigint[]))';
                array_push($p, '{'.implode(',', $services).'}', '{'.implode(',', $clients).'}');
            } else {
                // Quelques clients seulement : on part de leurs réservations (index du client), matérialisées avant le tri.
                $from = 'm';
                $with = 'WITH m AS MATERIALIZED (SELECT * FROM bookings WHERE client_id = ANY(?::bigint[])) ';
                $p[] = '{'.implode(',', $clients).'}';
            }
        }
        if (null !== $clientId) {
            $w[] = 'client_id = ?';
            $p[] = $clientId;
        }
        if (null !== $status) {
            $w[] = 'status = ?';
            $p[] = $status;
        }
        if (null !== $cursor) {
            $raw = Fmt::unb64($cursor);
            if (null === $raw || !preg_match('/^(\d{1,15}):(\d{1,15})$/D', $raw, $m)) {
                throw new DomainError('invalid');
            }
            $w[] = '(start_at, id) > (?, ?)';
            array_push($p, (int) $m[1], (int) $m[2]);
        }
        // La limite (entier borné) s'écrit dans le texte : le planificateur doit la connaître pour arrêter le parcours.
        $sub = '(SELECT * FROM '.$from.($w ? ' WHERE '.implode(' AND ', $w) : '').' ORDER BY start_at, id LIMIT '.($limit + 1).')';
        $rows = $this->db->fetchAllAssociative(($with ?? '').sprintf(self::SELECT, $sub).' ORDER BY b.start_at, b.id', $p);
        $next = null;
        if (\count($rows) > $limit) {
            array_pop($rows);
            $l = $rows[$limit - 1];
            $next = Fmt::b64($l['start_at'].':'.$l['id']);
        }

        return [$rows, $next];
    }

    public static function json(array $b): array
    {
        return [
            'id' => $b['id'], 'status' => $b['status'], 'cancel_reason' => $b['cancel_reason'],
            'service' => ['id' => $b['service_id'], 'name' => $b['service_name']],
            'staff' => ['id' => $b['staff_id'], 'name' => $b['staff_name']],
            'client' => ['id' => $b['client_id'], 'name' => $b['client_name']],
            'start' => Fmt::instant($b['start_at']), 'end' => Fmt::instant($b['end_at']), 'duration_min' => $b['duration_min'],
            'price_cents' => $b['price_cents'], 'code' => $b['code'], 'discount_percent' => $b['discount_percent'],
            'discount_cents' => $b['discount_cents'], 'total_cents' => $b['total_cents'], 'attachment_count' => $b['attachment_count'],
        ];
    }
}
