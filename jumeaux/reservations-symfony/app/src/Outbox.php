<?php

namespace App;

use Doctrine\DBAL\Connection;

/** Boîte d'envoi : aucun e-mail ne part sur le réseau. */
final class Outbox
{
    public function __construct(private readonly Connection $db)
    {
    }

    public function send(string $kind, string $to, ?int $bookingId, string $subject, string $body, int $now): void
    {
        $this->db->executeStatement(
            'INSERT INTO outbox (kind, to_addr, booking_id, subject, body, sent_at) VALUES (?, ?, ?, ?, ?, ?)',
            [$kind, $to, $bookingId, $subject, $body, $now],
        );
    }
}
