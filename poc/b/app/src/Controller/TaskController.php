<?php

namespace App\Controller;

use App\Http\TaskFilter;
use App\Service\TodoWriter;
use App\Service\Validation;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\Routing\Attribute\Route;

final class TaskController extends BaseController
{
    #[Route('/tasks/{id<\d{1,18}>}', name: 'task_show', methods: ['GET'])]
    public function show(int $id): Response
    {
        return $this->renderTask($this->requireTask($id, self::READ), []);
    }

    #[Route('/tasks/{id<\d{1,18}>}', name: 'task_update', methods: ['POST'])]
    public function update(int $id, Request $request, TodoWriter $writer): Response
    {
        $this->checkCsrf($request);
        $task = $this->requireTask($id, self::WRITE);
        // A field missing from the request keeps its current value; an empty due date clears it.
        $form = [
            'title' => (string) $request->request->get('title', $task['title']),
            'due' => (string) $request->request->get('due', $task['due'] ?? ''),
            'priority' => (string) $request->request->get('priority', $task['priority']),
        ];
        $title = Validation::title($form['title']);
        $due = '' === $form['due'] ? null : Validation::date($form['due']);
        $priority = Validation::priority($form['priority']);
        $error = match (true) {
            null === $title => 'Le titre doit contenir de 1 à 200 caractères.',
            '' !== $form['due'] && null === $due => 'L’échéance doit être une date au format AAAA-MM-JJ.',
            null === $priority => 'La priorité doit être low, normal ou high.',
            default => null,
        };
        if (null !== $error) {
            return $this->renderTask($task, ['edit_error' => $error, 'edit_form' => $form]);
        }
        $writer->updateTask($id, $title, $due, $priority);

        return $this->redirectToRoute('list_show', ['id' => $task['list_id']]);
    }

    #[Route('/tasks/{id<\d{1,18}>}/toggle', name: 'task_toggle', methods: ['POST'])]
    public function toggle(int $id, Request $request, TodoWriter $writer): Response
    {
        $this->checkCsrf($request);
        $task = $this->requireTask($id, self::WRITE);
        $writer->toggleTask($id);

        return $this->backToList($task['list_id'], $request);
    }

    #[Route('/tasks/{id<\d{1,18}>}/delete', name: 'task_delete', methods: ['POST'])]
    public function delete(int $id, Request $request, TodoWriter $writer): Response
    {
        $this->checkCsrf($request);
        $task = $this->requireTask($id, self::WRITE);
        $writer->deleteTask($id);

        return $this->backToList($task['list_id'], $request);
    }

    #[Route('/tasks/{id<\d{1,18}>}/tags', name: 'task_tag_add', methods: ['POST'])]
    public function addTag(int $id, Request $request, TodoWriter $writer): Response
    {
        $this->checkCsrf($request);
        $task = $this->requireTask($id, self::WRITE);
        $raw = (string) $request->request->get('name', '');
        $name = Validation::tagName($raw);
        if (null === $name) {
            return $this->renderTask($task, ['tag_error' => 'Le nom de l’étiquette doit contenir de 1 à 50 caractères.', 'tag_value' => $raw]);
        }
        if (!$writer->addTag($id, $task['list_id'], $name)) {
            return $this->renderTask($task, ['tag_error' => 'Une tâche porte au plus 20 étiquettes.', 'tag_value' => $raw]);
        }

        return $this->redirectToRoute('task_show', ['id' => $id]);
    }

    #[Route('/tasks/{id<\d{1,18}>}/tags/{tagId<\d{1,18}>}/remove', name: 'task_tag_remove', methods: ['POST'])]
    public function removeTag(int $id, int $tagId, Request $request, TodoWriter $writer): Response
    {
        $this->checkCsrf($request);
        $this->requireTask($id, self::WRITE);
        $writer->removeTag($id, $tagId);

        return $this->redirectToRoute('task_show', ['id' => $id]);
    }

    private function backToList(int $listId, Request $request): Response
    {
        try {
            $params = TaskFilter::fromQuery($request->request)->params();
            $cursor = $request->request->get('cursor');
            if (\is_string($cursor) && '' !== $cursor) {
                $params['cursor'] = $cursor;
            }
        } catch (\InvalidArgumentException) {
            $params = [];
        }

        return $this->redirectToRoute('list_show', ['id' => $listId] + $params);
    }

    /**
     * @param array<string, mixed> $task
     * @param array<string, mixed> $extra
     */
    private function renderTask(array $task, array $extra): Response
    {
        return $this->render('task.html.twig', $extra + [
            'task' => $task,
            'tags' => $this->queries->tagsForTasks([$task['id']])[$task['id']] ?? [],
            'can_write' => self::level($task['role']) >= self::WRITE,
        ]);
    }
}
