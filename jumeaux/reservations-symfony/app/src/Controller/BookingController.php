<?php

namespace App\Controller;

use App\Bookings;
use App\DomainError;
use App\Fmt;
use Doctrine\DBAL\ParameterType;
use Symfony\Component\HttpFoundation\File\UploadedFile;
use Symfony\Component\HttpFoundation\HeaderUtils;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpKernel\Attribute\AsController;
use Symfony\Component\HttpKernel\Exception\NotFoundHttpException;
use Symfony\Component\Routing\Attribute\Route;

#[AsController]
final class BookingController extends Web
{
    private const ID = ['id' => '\d{1,15}'];
    private const MAX_BYTES = 2097152;
    private const MAGIC = ['%PDF-' => 'application/pdf', "\x89PNG\r\n\x1a\n" => 'image/png', "\xFF\xD8\xFF" => 'image/jpeg'];

    #[Route('/services/{id}/slots', methods: ['GET'], requirements: self::ID)]
    public function slots(Request $r, int $id): Response
    {
        $this->need($r, 'client');
        $svc = $this->bookings->activeService($id) ?? throw new NotFoundHttpException();
        $now = $this->clock->now();
        $staff = $this->bookings->allStaff();
        $dateIn = $r->query->get('date');
        $staffIn = $r->query->get('staff_id');
        $day = null === $dateIn || '' === $dateIn ? Fmt::today($now) : Fmt::parseDate($dateIn);
        $staffId = null === $staffIn || '' === $staffIn ? ($staff[0]['id'] ?? null) : Fmt::parseInt($staffIn);
        $v = ['svc' => $svc, 'staff' => $staff, 'date' => null === $day ? (string) $dateIn : Fmt::date($day), 'staffId' => $staffId, 'slots' => []];
        if (null === $day || !$this->bookings->dayInWindow($day, $now) || null === $staffId || !\in_array($staffId, array_column($staff, 'id'), true)) {
            return $this->page($r, 'slots.html.twig', $v + ['error' => 'Date ou membre du personnel invalide.']);
        }
        $v['slots'] = $this->bookings->slots($svc['duration_min'], $staffId, $day, $now);

        return $this->page($r, 'slots.html.twig', $v);
    }

    #[Route('/services/{id}/book', methods: ['GET', 'POST'], requirements: self::ID)]
    public function book(Request $r, int $id): Response
    {
        $u = $this->need($r, 'client');
        $svc = $this->bookings->activeService($id) ?? throw new NotFoundHttpException();
        $staffId = Fmt::parseInt($r->request->get('staff_id') ?? $r->query->get('staff_id'));
        $start = Fmt::parseInstant($r->request->get('start') ?? $r->query->get('start'));
        $staff = null === $staffId ? null : $this->bookings->staff($staffId);
        $code = (string) $r->request->get('code', '');
        $v = ['svc' => $svc, 'staff' => $staff, 'start' => $start, 'code' => $code];
        if (null === $staff || null === $start) {
            return $this->page($r, 'book.html.twig', ['error' => DomainError::TEXT['invalid']] + $v);
        }
        if ($r->isMethod('POST')) {
            $this->csrf($r);
            try {
                return $this->to('/bookings/'.$this->bookings->create($u, $svc, $staffId, $start, $code));
            } catch (DomainError $e) {
                return $this->page($r, 'book.html.twig', ['error' => 'invalid' === $e->errorCode ? DomainError::TEXT['slot_taken'] : $e->text()] + $v);
            }
        }
        $free = $this->bookings->startOk($start, $svc['duration_min'], $this->clock->now())
            && \in_array($start, $this->bookings->slots($svc['duration_min'], $staffId, $start - $start % 86400, $this->clock->now()), true);

        return $this->page($r, 'book.html.twig', ['error' => $free ? null : DomainError::TEXT['slot_taken']] + $v);
    }

    #[Route('/bookings', methods: ['GET'])]
    public function list(Request $r): Response
    {
        $u = $this->need($r, 'client');

        return $this->page($r, 'bookings.html.twig', $this->listing($r, $u['id'], false) + ['staffView' => false]);
    }

    #[Route('/bookings/{id}', methods: ['GET'], requirements: self::ID)]
    public function show(Request $r, int $id, ?string $error = null): Response
    {
        $u = $this->need($r);
        $b = $this->bookings->find($id, $u) ?? throw new NotFoundHttpException();
        $now = $this->clock->now();
        $manage = 'client' === $u['role'] && 'cancelled' !== $b['status'];

        return $this->page($r, 'booking.html.twig', [
            'error' => $error, 'b' => $b,
            'files' => $b['attachment_count'] ? $this->db->fetchAllAssociative('SELECT id, filename, size FROM attachments WHERE booking_id = ? ORDER BY id', [$id]) : [],
            'canConfirm' => 'pending' === $b['status'],
            'canCancel' => Bookings::canCancel($b, $u, $now),
            'canDelete' => $manage,
            'canAdd' => $manage && $b['attachment_count'] < 3,
        ]);
    }

    #[Route('/bookings/{id}/{action}', methods: ['POST'], requirements: self::ID + ['action' => 'confirm|cancel'])]
    public function act(Request $r, int $id, string $action): Response
    {
        $u = $this->need($r);
        $this->csrf($r);
        try {
            $this->bookings->$action($id, $u);
        } catch (DomainError $e) {
            if ('not_found' === $e->errorCode) {
                throw $e;
            }

            return $this->show($r, $id, $e->text());
        }

        return $this->to('/bookings/'.$id);
    }

    #[Route('/bookings/{id}/attachments', methods: ['POST'], requirements: self::ID)]
    public function attach(Request $r, int $id): Response
    {
        $u = $this->need($r, 'client');
        if ((int) $r->server->get('CONTENT_LENGTH') > 16 * 1048576) {
            return $this->show($r, $id, 'Fichier trop volumineux.')->setStatusCode(413);
        }
        $this->csrf($r);
        $f = $r->files->get('file');
        // Le nom complet tel qu'envoyé (« ../x.pdf », « ..\\x.pdf » compris) : il n'est qu'un libellé, gardé en base et
        // échappé à l'affichage. Symfony n'en rend que le dernier segment (getClientOriginalName) ou change les « \\ »
        // en « / » (getClientOriginalPath) : on lit donc le nom brut reçu par PHP.
        $raw = $_FILES['file']['full_path'] ?? null;
        $name = $f instanceof UploadedFile ? (\is_string($raw) && '' !== $raw ? $raw : $f->getClientOriginalName()) : '';
        $error = match (true) {
            !$f instanceof UploadedFile => 'Choisissez un fichier.',
            \in_array($f->getError(), [\UPLOAD_ERR_INI_SIZE, \UPLOAD_ERR_FORM_SIZE], true) => 'Le fichier dépasse 2 Mio.',
            !$f->isValid() => 'Le fichier n\'a pas pu être reçu.',
            $f->getSize() < 1 || $f->getSize() > self::MAX_BYTES => 'Le fichier doit peser de 1 octet à 2 Mio.',
            !mb_check_encoding($name, 'UTF-8') || mb_strlen($name) < 1 || mb_strlen($name) > 100 || preg_match('/[\x00-\x1f\x7f]/', $name) => 'Le nom du fichier doit compter de 1 à 100 caractères.',
            default => null,
        };
        $mime = null;
        if (null === $error) {
            $content = file_get_contents($f->getPathname());
            foreach (self::MAGIC as $magic => $type) {
                if (str_starts_with($content, $magic)) {
                    $mime = $type;
                }
            }
            if (null === $mime) {
                $error = 'Seuls les fichiers PDF, PNG et JPEG sont acceptés.';
            }
        }
        if (null === $error) {
            $error = $this->db->transactional(function () use ($id, $u, $name, $mime, $content) {
                $b = $this->db->fetchAssociative('SELECT client_id, status FROM bookings WHERE id = ? FOR UPDATE', [$id]);
                if (!$b || $b['client_id'] !== $u['id']) {
                    throw new NotFoundHttpException();
                }
                if ('cancelled' === $b['status']) {
                    return 'Cette réservation est annulée.';
                }
                if ($this->db->fetchOne('SELECT count(*) FROM attachments WHERE booking_id = ?', [$id]) >= 3) {
                    return 'Trois pièces jointes au plus par réservation.';
                }
                $this->db->executeStatement('INSERT INTO attachments (booking_id, filename, mime, size, content) VALUES (?, ?, ?, ?, ?)',
                    [$id, $name, $mime, \strlen($content), $content], [4 => ParameterType::LARGE_OBJECT]);

                return null;
            });
        }

        return null === $error ? $this->to('/bookings/'.$id) : $this->show($r, $id, $error);
    }

    #[Route('/attachments/{id}', methods: ['GET'], requirements: self::ID)]
    public function download(Request $r, int $id): Response
    {
        $u = $this->need($r);
        $a = $this->db->fetchAssociative('SELECT a.filename, a.mime, a.content, b.client_id FROM attachments a JOIN bookings b ON b.id = a.booking_id WHERE a.id = ?', [$id]);
        if (!$a || ('client' === $u['role'] && $a['client_id'] !== $u['id'])) {
            throw new NotFoundHttpException();
        }
        // Le nom proposé à l'enregistrement n'est jamais un chemin : dernier segment seulement, sans « .. » ni point initial.
        $shown = rawurldecode($a['filename']); // « %2e%2e%2f » se traite comme « ../ »
        $shown = mb_check_encoding($shown, 'UTF-8') ? $shown : $a['filename'];
        $base = preg_replace('/\.{2,}/', '.', (string) preg_replace('~^.*[/\\\\]~s', '', $shown));
        $base = ltrim($base, '. ');
        $base = '' === $base ? 'fichier' : $base;
        $disposition = HeaderUtils::makeDisposition('attachment', $base, (string) preg_replace('/[^\x20-\x7e]|%/', '_', $base));

        return new Response(\is_resource($a['content']) ? stream_get_contents($a['content']) : $a['content'], 200, [
            'Content-Type' => $a['mime'],
            'Content-Disposition' => $disposition,
            'X-Content-Type-Options' => 'nosniff',
            'Content-Security-Policy' => "default-src 'none'; sandbox",
        ]);
    }

    #[Route('/attachments/{id}/delete', methods: ['POST'], requirements: self::ID)]
    public function deleteAttachment(Request $r, int $id): Response
    {
        $u = $this->need($r, 'client');
        $this->csrf($r);
        $a = $this->db->fetchAssociative('SELECT a.booking_id, b.client_id, b.status FROM attachments a JOIN bookings b ON b.id = a.booking_id WHERE a.id = ?', [$id]);
        if (!$a || $a['client_id'] !== $u['id']) {
            throw new NotFoundHttpException();
        }
        if ('cancelled' === $a['status']) {
            return $this->show($r, $a['booking_id'], 'Cette réservation est annulée.');
        }
        $this->db->executeStatement('DELETE FROM attachments WHERE id = ?', [$id]);

        return $this->to('/bookings/'.$a['booking_id']);
    }
}
