<?php

namespace App;

use Doctrine\DBAL\Connection;

/** Tâche planifiée (section 3.6) : expiration puis rappel, en deux requêtes ensemblistes. */
final class Jobs
{
    private const INSTANT = "to_char(to_timestamp(x.start_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')";

    public function __construct(private readonly Connection $db, private readonly Clock $clock)
    {
    }

    /** @return array{expired:int,reminded:int} */
    public function run(): array
    {
        $now = $this->clock->now();

        return $this->db->transactional(function (Connection $db) use ($now) {
            $db->executeStatement('SELECT pg_advisory_xact_lock(-1)');
            $expired = $db->executeStatement(
                "WITH x AS (
                    UPDATE bookings SET status = 'cancelled', cancel_reason = 'expired'
                    WHERE status = 'pending' AND (created_at <= ? OR start_at <= ?)
                    RETURNING id, client_id, service_id, start_at
                 )
                 INSERT INTO outbox (kind, to_addr, booking_id, subject, body, sent_at)
                 SELECT 'booking_cancelled', u.email, x.id, 'Réservation annulée',
                        'Votre réservation « ' || s.name || ' » du ' || ".self::INSTANT." || ' est annulée. Motif : expired', ?
                 FROM x JOIN users u ON u.id = x.client_id JOIN services s ON s.id = x.service_id
                 ORDER BY x.start_at, x.id",
                [$now - 7200, $now, $now],
            );
            $reminded = $db->executeStatement(
                "WITH x AS (
                    UPDATE bookings SET reminded_at = ?
                    WHERE status = 'confirmed' AND reminded_at IS NULL AND start_at > ? AND start_at <= ?
                    RETURNING id, client_id, service_id, start_at
                 )
                 INSERT INTO outbox (kind, to_addr, booking_id, subject, body, sent_at)
                 SELECT 'booking_reminder', u.email, x.id, 'Rappel de votre rendez-vous',
                        'Rappel : votre réservation « ' || s.name || ' » commence le ' || ".self::INSTANT." || '.', ?
                 FROM x JOIN users u ON u.id = x.client_id JOIN services s ON s.id = x.service_id
                 ORDER BY x.start_at, x.id",
                [$now, $now, $now + 86400, $now],
            );

            return ['expired' => (int) $expired, 'reminded' => (int) $reminded];
        });
    }
}
