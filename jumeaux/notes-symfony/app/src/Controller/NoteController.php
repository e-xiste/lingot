<?php

namespace App\Controller;

use App\Domain\Attachments;
use App\Domain\DomainError;
use App\Domain\Db;
use App\Domain\Notes;
use App\Http\Page;
use Symfony\Component\HttpFoundation\BinaryFileResponse;
use Symfony\Component\HttpFoundation\File\UploadedFile;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpFoundation\ResponseHeaderBag;
use Symfony\Component\Routing\Attribute\Route;
use Twig\Environment;

final class NoteController extends Page
{
    private const ID = ['id' => '\d{1,18}'];

    public function __construct(Environment $twig, private readonly Notes $notes, private readonly Attachments $attachments)
    {
        parent::__construct($twig);
    }

    #[Route('/notes/{id}', requirements: self::ID, methods: ['GET'])]
    public function show(Request $request, int $id, ?string $error = null, int $status = 200, ?array $draft = null): Response
    {
        [$note, $role] = $this->notes->get(self::me($request)->id, $id);

        return $this->render($request, 'note.html.twig', [
            'note' => $note,
            'role' => $role,
            'canEdit' => Db::RANK[$role] >= Db::RANK['editor'],
            'attachments' => $this->attachments->ofNote($id),
            'error' => $error,
            'draft' => $draft,
        ], $status);
    }

    #[Route('/notes/{id}/edit', requirements: self::ID, methods: ['POST'])]
    public function edit(Request $request, int $id): Response
    {
        $v = self::field($request, 'version');
        $version = preg_match('/^\d{1,9}$/', $v) ? (int) $v : -1;

        $draft = ['title' => self::field($request, 'title'), 'body' => self::field($request, 'body')];

        return $this->act($request, $id, fn (int $me) => $this->notes->update($me, $id, $draft['title'], $draft['body'], $version), $draft);
    }

    #[Route('/notes/{id}/pin', requirements: self::ID, methods: ['POST'])]
    public function pin(Request $request, int $id): Response
    {
        return $this->act($request, $id, fn (int $me) => $this->notes->setPin($me, $id, true));
    }

    #[Route('/notes/{id}/unpin', requirements: self::ID, methods: ['POST'])]
    public function unpin(Request $request, int $id): Response
    {
        return $this->act($request, $id, fn (int $me) => $this->notes->setPin($me, $id, false));
    }

    #[Route('/notes/{id}/keywords', requirements: self::ID, methods: ['POST'])]
    public function addKeyword(Request $request, int $id): Response
    {
        return $this->act($request, $id, fn (int $me) => $this->notes->addKeyword($me, $id, self::field($request, 'word')));
    }

    #[Route('/notes/{id}/keywords/remove', requirements: self::ID, methods: ['POST'])]
    public function removeKeyword(Request $request, int $id): Response
    {
        return $this->act($request, $id, fn (int $me) => $this->notes->removeKeyword($me, $id, self::field($request, 'word')));
    }

    #[Route('/notes/{id}/remind', requirements: self::ID, methods: ['POST'])]
    public function remind(Request $request, int $id): Response
    {
        return $this->act($request, $id, fn (int $me) => $this->notes->setReminder($me, $id, self::field($request, 'remind_on')));
    }

    #[Route('/notes/{id}/attachments', requirements: self::ID, methods: ['POST'])]
    public function attach(Request $request, int $id): Response
    {
        $file = $request->files->get('file');

        return $this->act($request, $id, fn (int $me) => $this->attachments->add($me, $id, $file instanceof UploadedFile ? $file : null));
    }

    #[Route('/notes/{id}/attachments/{attachment}/remove', requirements: ['id' => '\d{1,18}', 'attachment' => '\d{1,18}'], methods: ['POST'])]
    public function detach(Request $request, int $id, int $attachment): Response
    {
        return $this->act($request, $id, fn (int $me) => $this->attachments->remove($me, $id, $attachment));
    }

    #[Route('/notes/{id}/delete', requirements: self::ID, methods: ['POST'])]
    public function delete(Request $request, int $id): Response
    {
        $notebook = $this->notes->delete(self::me($request)->id, $id);

        return self::go("/notebooks/$notebook");
    }

    #[Route('/notes/{id}/history', requirements: self::ID, methods: ['GET'])]
    public function history(Request $request, int $id): Response
    {
        $me = self::me($request)->id;
        [$note, $role] = $this->notes->get($me, $id);
        $page = $this->notes->versions($me, $id, self::query($request, 'cursor'), 20);

        return $this->render($request, 'history.html.twig', [
            'note' => $note,
            'canEdit' => Db::RANK[$role] >= Db::RANK['editor'],
            'versions' => $page['rows'],
            'next' => self::nextQuery($request, $page['next']),
        ]);
    }

    #[Route('/notes/{id}/versions/{version}', requirements: ['id' => '\d{1,18}', 'version' => '\d{1,9}'], methods: ['GET'])]
    public function version(Request $request, int $id, int $version): Response
    {
        return $this->render($request, 'version.html.twig', [
            'noteId' => $id,
            'v' => $this->notes->version(self::me($request)->id, $id, $version),
        ]);
    }

    #[Route('/notes/{id}/versions/{version}/restore', requirements: ['id' => '\d{1,18}', 'version' => '\d{1,9}'], methods: ['POST'])]
    public function restore(Request $request, int $id, int $version): Response
    {
        $this->notes->restore(self::me($request)->id, $id, $version);

        return self::go("/notes/$id");
    }

    #[Route('/attachments/{id}', requirements: self::ID, methods: ['GET'])]
    public function download(Request $request, int $id): Response
    {
        $a = $this->attachments->get(self::me($request)->id, $id);
        $response = new BinaryFileResponse($a['path'], 200, [
            'Content-Type' => 'application/octet-stream',
            'X-Content-Type-Options' => 'nosniff',
            'Cache-Control' => 'private, no-store',
        ], false, null, false, false);
        $fallback = preg_replace('/[^\x20-\x7e]|[\/\\\\%"]/', '_', $a['name']);
        $response->setContentDisposition(ResponseHeaderBag::DISPOSITION_ATTACHMENT, $a['name'], $fallback);

        return $response;
    }

    /** Runs a note action: redirect to the note, or show the note with the error. */
    private function act(Request $request, int $id, callable $action, ?array $draft = null): Response
    {
        try {
            $action(self::me($request)->id);
        } catch (DomainError $e) {
            if ('invalid' !== $e->reason && 'conflict' !== $e->reason) {
                throw $e;
            }

            // After a conflict the form shows the current version; after an invalid edit, what was typed.
            return $this->show($request, $id, $e->getMessage(), 'conflict' === $e->reason ? 409 : 422, 'invalid' === $e->reason ? $draft : null);
        }

        return self::go("/notes/$id");
    }
}
