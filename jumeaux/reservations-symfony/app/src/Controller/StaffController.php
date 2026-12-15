<?php

namespace App\Controller;

use App\Fmt;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpKernel\Attribute\AsController;
use Symfony\Component\Routing\Attribute\Route;

#[AsController]
final class StaffController extends Web
{
    #[Route('/staff/bookings', methods: ['GET'])]
    public function list(Request $r): Response
    {
        $this->need($r, 'staff', 'admin');

        return $this->page($r, 'bookings.html.twig', $this->listing($r, null, true) + ['staffView' => true]);
    }

    #[Route('/staff/planning', methods: ['GET'])]
    public function planning(Request $r): Response
    {
        $u = $this->need($r, 'staff', 'admin');
        $staff = $this->bookings->allStaff();
        $dateIn = $r->query->get('date');
        $staffIn = $r->query->get('staff_id');
        $day = null === $dateIn || '' === $dateIn ? Fmt::today($this->clock->now()) : Fmt::parseDate($dateIn);
        $staffId = null === $staffIn || '' === $staffIn ? ('staff' === $u['role'] ? $u['id'] : ($staff[0]['id'] ?? null)) : Fmt::parseInt($staffIn);
        $v = ['staff' => $staff, 'date' => null === $day ? (string) $dateIn : Fmt::date($day), 'staffId' => $staffId, 'rows' => [], 'minutes' => 0, 'percent' => 0];
        if (null === $day || null === $staffId || !\in_array($staffId, array_column($staff, 'id'), true)) {
            return $this->page($r, 'planning.html.twig', $v + ['error' => 'Date ou membre du personnel invalide.']);
        }
        $v['rows'] = $this->db->fetchAllAssociative(
            "SELECT b.id, b.start_at, b.end_at, b.status, b.duration_min,
                (SELECT name FROM users WHERE id = b.client_id) AS client_name, (SELECT name FROM services WHERE id = b.service_id) AS service_name
             FROM bookings b
             WHERE b.staff_id = ? AND b.status IN ('pending', 'confirmed') AND b.start_at >= ? AND b.start_at < ?
             ORDER BY b.start_at, b.id",
            [$staffId, $day, $day + 86400],
        );
        $v['minutes'] = array_sum(array_column($v['rows'], 'duration_min'));
        $v['percent'] = intdiv(200 * $v['minutes'] + 540, 1080);

        return $this->page($r, 'planning.html.twig', $v);
    }
}
