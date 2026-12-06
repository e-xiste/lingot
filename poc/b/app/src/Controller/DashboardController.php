<?php

namespace App\Controller;

use App\Service\TodoWriter;
use App\Service\Validation;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\Routing\Attribute\Route;

final class DashboardController extends BaseController
{
    #[Route('/', name: 'dashboard', methods: ['GET'])]
    public function index(): Response
    {
        return $this->renderDashboard(null, '');
    }

    #[Route('/lists', name: 'list_create', methods: ['POST'])]
    public function create(Request $request, TodoWriter $writer): Response
    {
        $this->checkCsrf($request);
        $raw = (string) $request->request->get('name', '');
        $name = Validation::listName($raw);
        if (null === $name) {
            return $this->renderDashboard('Le nom de la liste doit contenir de 1 à 200 caractères.', $raw);
        }
        $id = $writer->createList($this->currentUser(), $name);

        return $this->redirectToRoute('list_show', ['id' => $id]);
    }

    private function renderDashboard(?string $error, string $name): Response
    {
        return $this->render('dashboard.html.twig', [
            'lists' => $this->queries->dashboard($this->currentUser()->getId()),
            'error' => $error,
            'new_name' => $name,
        ]);
    }

    #[Route('/today', name: 'today', methods: ['GET'])]
    public function today(): Response
    {
        return $this->render('today.html.twig', [
            'tasks' => $this->queries->todayTasks($this->currentUser()->getId()),
            'today' => $this->queries::today(),
        ]);
    }
}
