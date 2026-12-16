<?php

namespace App\Controller;

use App\Domain\DomainError;
use App\Domain\Notebooks;
use App\Domain\Notes;
use App\Http\Page;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\Routing\Attribute\Route;
use Twig\Environment;

final class NotebookController extends Page
{
    public function __construct(Environment $twig, private readonly Notebooks $notebooks, private readonly Notes $notes)
    {
        parent::__construct($twig);
    }

    #[Route('/', methods: ['GET'])]
    public function home(Request $request, ?string $error = null, int $status = 200): Response
    {
        return $this->render($request, 'home.html.twig', [
            'notebooks' => $this->notebooks->mine(self::me($request)->id),
            'error' => $error,
        ], $status);
    }

    #[Route('/notebooks', methods: ['POST'])]
    public function create(Request $request): Response
    {
        try {
            $id = $this->notebooks->create(self::me($request)->id, self::field($request, 'name'));
        } catch (DomainError $e) {
            return $this->home($request, $e->getMessage(), 422);
        }

        return self::go("/notebooks/$id");
    }

    #[Route('/notebooks/{id}', requirements: ['id' => '\d{1,18}'], methods: ['GET'])]
    public function show(Request $request, int $id, ?string $error = null, int $status = 200): Response
    {
        $me = self::me($request)->id;
        $notebook = $this->notebooks->get($me, $id);
        $pinned = 'true' === self::query($request, 'pinned');
        $keyword = self::query($request, 'keyword');
        $page = $this->notes->list($me, $id, $pinned, null === $keyword || '' === $keyword ? null : $keyword, self::query($request, 'cursor'), 20);

        return $this->render($request, 'notebook.html.twig', [
            'nb' => $notebook,
            'notes' => $page['rows'],
            'next' => self::nextQuery($request, $page['next']),
            'keywords' => $this->notes->notebookKeywords($id),
            'pinned' => $pinned,
            'keyword' => $keyword,
            'error' => $error,
        ], $status);
    }

    #[Route('/notebooks/{id}/notes', requirements: ['id' => '\d{1,18}'], methods: ['POST'])]
    public function createNote(Request $request, int $id): Response
    {
        try {
            $note = $this->notes->create(self::me($request)->id, $id, self::field($request, 'title'), self::field($request, 'body'));
        } catch (DomainError $e) {
            if ('invalid' !== $e->reason) {
                throw $e;
            }

            return $this->show($request, $id, $e->getMessage(), 422);
        }

        return self::go("/notes/$note");
    }

    #[Route('/notebooks/{id}/rename', requirements: ['id' => '\d{1,18}'], methods: ['POST'])]
    public function rename(Request $request, int $id): Response
    {
        try {
            $this->notebooks->rename(self::me($request)->id, $id, self::field($request, 'name'));
        } catch (DomainError $e) {
            if ('invalid' !== $e->reason) {
                throw $e;
            }

            return $this->show($request, $id, $e->getMessage(), 422);
        }

        return self::go("/notebooks/$id");
    }

    #[Route('/notebooks/{id}/delete', requirements: ['id' => '\d{1,18}'], methods: ['POST'])]
    public function delete(Request $request, int $id): Response
    {
        $this->notebooks->delete(self::me($request)->id, $id);

        return self::go('/');
    }

    #[Route('/notebooks/{id}/members', requirements: ['id' => '\d{1,18}'], methods: ['GET'])]
    public function members(Request $request, int $id, ?string $error = null, int $status = 200): Response
    {
        $me = self::me($request)->id;

        return $this->render($request, 'members.html.twig', [
            'nb' => $this->notebooks->get($me, $id),
            'members' => $this->notebooks->members($me, $id),
            'error' => $error,
        ], $status);
    }

    #[Route('/notebooks/{id}/members', requirements: ['id' => '\d{1,18}'], methods: ['POST'])]
    public function invite(Request $request, int $id): Response
    {
        return $this->memberAction($request, $id, fn (int $me) => $this->notebooks->invite($me, $id, self::field($request, 'email'), self::field($request, 'role')));
    }

    #[Route('/notebooks/{id}/members/{user}/role', requirements: ['id' => '\d{1,18}', 'user' => '\d{1,18}'], methods: ['POST'])]
    public function role(Request $request, int $id, int $user): Response
    {
        return $this->memberAction($request, $id, fn (int $me) => $this->notebooks->changeRole($me, $id, $user, self::field($request, 'role')));
    }

    #[Route('/notebooks/{id}/members/{user}/remove', requirements: ['id' => '\d{1,18}', 'user' => '\d{1,18}'], methods: ['POST'])]
    public function remove(Request $request, int $id, int $user): Response
    {
        return $this->memberAction($request, $id, fn (int $me) => $this->notebooks->remove($me, $id, $user));
    }

    #[Route('/notebooks/{id}/members/{user}/transfer', requirements: ['id' => '\d{1,18}', 'user' => '\d{1,18}'], methods: ['POST'])]
    public function transfer(Request $request, int $id, int $user): Response
    {
        return $this->memberAction($request, $id, fn (int $me) => $this->notebooks->transfer($me, $id, $user));
    }

    #[Route('/notebooks/{id}/leave', requirements: ['id' => '\d{1,18}'], methods: ['POST'])]
    public function leave(Request $request, int $id): Response
    {
        $me = self::me($request)->id;
        try {
            $this->notebooks->remove($me, $id, $me);
        } catch (DomainError $e) {
            if ('invalid' !== $e->reason) {
                throw $e;
            }

            return $this->members($request, $id, $e->getMessage(), 422);
        }

        return self::go('/');
    }

    private function memberAction(Request $request, int $id, callable $action): Response
    {
        try {
            $action(self::me($request)->id);
        } catch (DomainError $e) {
            if ('invalid' !== $e->reason) {
                throw $e;
            }

            return $this->members($request, $id, $e->getMessage(), 422);
        }

        return self::go("/notebooks/$id/members");
    }
}
