<?php

namespace App\Controller;

use App\Domain\DomainError;
use App\Domain\Notes;
use App\Http\Page;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\Routing\Attribute\Route;
use Twig\Environment;

final class ListController extends Page
{
    public function __construct(Environment $twig, private readonly Notes $notes)
    {
        parent::__construct($twig);
    }

    #[Route('/search', methods: ['GET'])]
    public function search(Request $request): Response
    {
        $q = self::query($request, 'q');
        $vars = ['q' => $q ?? '', 'notes' => [], 'next' => null, 'error' => null];
        $status = 200;
        if (null !== $q) {
            try {
                $page = $this->notes->search(self::me($request)->id, $q, self::query($request, 'cursor'), 20);
                $vars['notes'] = $page['rows'];
                $vars['next'] = self::nextQuery($request, $page['next']);
            } catch (DomainError $e) {
                $vars['error'] = $e->getMessage();
                $status = 422;
            }
        }

        return $this->render($request, 'search.html.twig', $vars, $status);
    }

    #[Route('/reminders', methods: ['GET'])]
    public function reminders(Request $request): Response
    {
        $page = $this->notes->reminders(self::me($request)->id, self::query($request, 'cursor'), 50);

        return $this->render($request, 'reminders.html.twig', [
            'notes' => $page['rows'],
            'next' => self::nextQuery($request, $page['next']),
            'today' => gmdate('Y-m-d'),
        ]);
    }
}
