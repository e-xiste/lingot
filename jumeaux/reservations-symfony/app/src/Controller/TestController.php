<?php

namespace App\Controller;

use App\Clock;
use App\DomainError;
use App\Fmt;
use App\Jobs;
use Doctrine\DBAL\Connection;
use Symfony\Component\HttpFoundation\JsonResponse;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpKernel\Attribute\AsController;
use Symfony\Component\HttpKernel\Exception\NotFoundHttpException;
use Symfony\Component\Routing\Attribute\Route;

/** Points d'accès de test (annexe C) : inexistants sans TEST_TOKEN. */
#[AsController]
#[Route('/_test')]
final class TestController
{
    public function __construct(
        private readonly Connection $db,
        private readonly Clock $clock,
        private readonly Jobs $jobs,
        private readonly string $testToken,
    ) {
    }

    #[Route('/clock', methods: ['GET', 'PUT'])]
    public function clock(Request $r): JsonResponse
    {
        $this->guard($r);
        if ($r->isMethod('PUT')) {
            $in = json_decode($r->getContent(), true);
            if (!\is_array($in) || !\array_key_exists('now', $in)) {
                throw new DomainError('invalid');
            }
            $t = null === $in['now'] ? null : (Fmt::parseInstant($in['now']) ?? throw new DomainError('invalid'));
            $this->clock->set($t);
        }
        $fixed = $this->clock->fixed();

        return new JsonResponse(['now' => Fmt::instant($fixed ?? time()), 'fixed' => null !== $fixed]);
    }

    #[Route('/outbox', methods: ['GET', 'DELETE'])]
    public function outbox(Request $r): JsonResponse
    {
        $this->guard($r);
        if ($r->isMethod('DELETE')) {
            return new JsonResponse(['deleted' => (int) $this->db->executeStatement('DELETE FROM outbox')]);
        }
        $rows = $this->db->fetchAllAssociative('SELECT id, kind, to_addr AS "to", booking_id, subject, body, sent_at FROM outbox ORDER BY id');
        foreach ($rows as &$row) {
            $row['sent_at'] = Fmt::instant($row['sent_at']);
        }

        return new JsonResponse(json_encode(['rows' => $rows], \JSON_UNESCAPED_UNICODE | \JSON_UNESCAPED_SLASHES), 200, [], true);
    }

    #[Route('/jobs/run', methods: ['POST'])]
    public function run(Request $r): JsonResponse
    {
        $this->guard($r);

        return new JsonResponse($this->jobs->run());
    }

    private function guard(Request $r): void
    {
        $t = $r->headers->get('X-Test-Token');
        if ('' === $this->testToken || !\is_string($t) || !hash_equals($this->testToken, $t)) {
            throw new NotFoundHttpException();
        }
    }
}
