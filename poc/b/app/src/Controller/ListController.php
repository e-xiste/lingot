<?php

namespace App\Controller;

use App\Http\TaskFilter;
use App\Service\TodoWriter;
use App\Service\Validation;
use Symfony\Component\HttpFoundation\InputBag;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpKernel\Exception\BadRequestHttpException;
use Symfony\Component\Routing\Attribute\Route;

final class ListController extends BaseController
{
    #[Route('/lists/{id<\d{1,18}>}', name: 'list_show', methods: ['GET'])]
    public function show(int $id, Request $request): Response
    {
        $list = $this->requireList($id, self::READ);

        return $this->renderList($list, $this->filter($request), []);
    }

    #[Route('/lists/{id<\d{1,18}>}/rename', name: 'list_rename', methods: ['POST'])]
    public function rename(int $id, Request $request, TodoWriter $writer): Response
    {
        $this->checkCsrf($request);
        $list = $this->requireList($id, self::OWNER);
        $raw = (string) $request->request->get('name', '');
        $name = Validation::listName($raw);
        if (null === $name) {
            return $this->renderList($list, $this->filter($request), ['rename_error' => 'Le nom de la liste doit contenir de 1 à 200 caractères.', 'rename_value' => $raw]);
        }
        $writer->renameList($id, $name);

        return $this->redirectToRoute('list_show', ['id' => $id]);
    }

    #[Route('/lists/{id<\d{1,18}>}/delete', name: 'list_delete', methods: ['POST'])]
    public function delete(int $id, Request $request, TodoWriter $writer): Response
    {
        $this->checkCsrf($request);
        $this->requireList($id, self::OWNER);
        $writer->deleteList($id);

        return $this->redirectToRoute('dashboard');
    }

    #[Route('/lists/{id<\d{1,18}>}/tasks', name: 'task_create', methods: ['POST'])]
    public function createTask(int $id, Request $request, TodoWriter $writer): Response
    {
        $this->checkCsrf($request);
        $list = $this->requireList($id, self::WRITE);
        $form = [
            'title' => (string) $request->request->get('title', ''),
            'due' => (string) $request->request->get('due', ''),
            'priority' => (string) $request->request->get('priority', 'normal'),
        ];
        $title = Validation::title($form['title']);
        $due = '' === $form['due'] ? null : Validation::date($form['due']);
        $priority = Validation::priority('' === $form['priority'] ? 'normal' : $form['priority']);
        $error = match (true) {
            null === $title => 'Le titre doit contenir de 1 à 200 caractères.',
            '' !== $form['due'] && null === $due => 'L’échéance doit être une date au format AAAA-MM-JJ.',
            null === $priority => 'La priorité doit être low, normal ou high.',
            default => null,
        };
        if (null !== $error) {
            return $this->renderList($list, $this->filter($request), ['task_error' => $error, 'task_form' => $form]);
        }
        $writer->createTask($id, $title, $due, $priority);

        return $this->redirectToRoute('list_show', ['id' => $id] + $this->filter($request, true)->params());
    }

    /**
     * Reads the filter from the query string, or from the hidden fields of a form
     * when $fromForm is true (to come back to the same view after a POST).
     */
    private function filter(Request $request, bool $fromForm = false): TaskFilter
    {
        try {
            return TaskFilter::fromQuery($fromForm ? $request->request : $request->query);
        } catch (\InvalidArgumentException $e) {
            if ($fromForm) {
                return TaskFilter::fromQuery(new InputBag());
            }
            throw new BadRequestHttpException($e->getMessage());
        }
    }

    /**
     * @param array{id: int, name: string, role: string} $list
     * @param array<string, mixed>                       $extra
     */
    private function renderList(array $list, TaskFilter $filter, array $extra): Response
    {
        $page = $this->queries->listTasks($list['id'], $filter->done, $filter->tagId, $filter->cursor);
        $level = self::level($list['role']);

        return $this->render('list.html.twig', $extra + [
            'list' => $list,
            'tasks' => $page['rows'],
            'next_params' => null === $page['next'] ? null : $filter->params($page['next']),
            'filter' => $filter,
            'filter_params' => $filter->params($filter->cursor),
            'tags' => $this->queries->listTags($list['id']),
            'can_write' => $level >= self::WRITE,
            'is_owner' => $level >= self::OWNER,
            'today' => $this->queries::today(),
        ]);
    }
}
