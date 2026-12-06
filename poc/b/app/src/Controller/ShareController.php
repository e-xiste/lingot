<?php

namespace App\Controller;

use App\Entity\Member;
use App\Service\TodoWriter;
use App\Service\Validation;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\Routing\Attribute\Route;

final class ShareController extends BaseController
{
    #[Route('/lists/{id<\d{1,18}>}/share', name: 'share_show', methods: ['GET'])]
    public function show(int $id): Response
    {
        return $this->renderShare($this->requireList($id, self::OWNER), null, '', Member::READ);
    }

    #[Route('/lists/{id<\d{1,18}>}/share', name: 'share_add', methods: ['POST'])]
    public function add(int $id, Request $request, TodoWriter $writer): Response
    {
        $this->checkCsrf($request);
        $list = $this->requireList($id, self::OWNER);
        $raw = (string) $request->request->get('email', '');
        $role = (string) $request->request->get('role', '');
        if ('' === $role) {
            $role = Member::READ;
        }
        $email = Validation::email($raw);
        $error = null;
        if (null === $email) {
            $error = 'Adresse e-mail invalide.';
        } elseif (!\in_array($role, [Member::READ, Member::WRITE], true)) {
            $error = 'Le rôle doit être read ou write.';
        } else {
            $error = $writer->share($id, $email, $role);
        }
        if (null !== $error) {
            return $this->renderShare($list, $error, $raw, $role);
        }

        return $this->redirectToRoute('share_show', ['id' => $id]);
    }

    #[Route('/lists/{id<\d{1,18}>}/share/{userId<\d{1,18}>}/revoke', name: 'share_revoke', methods: ['POST'])]
    public function revoke(int $id, int $userId, Request $request, TodoWriter $writer): Response
    {
        $this->checkCsrf($request);
        $this->requireList($id, self::OWNER);
        $writer->revoke($id, $userId);

        return $this->redirectToRoute('share_show', ['id' => $id]);
    }

    /**
     * @param array{id: int, name: string, role: string} $list
     */
    private function renderShare(array $list, ?string $error, string $email, string $role): Response
    {
        return $this->render('share.html.twig', [
            'list' => $list,
            'members' => $this->queries->members($list['id']),
            'error' => $error,
            'email' => $email,
            'role' => $role,
        ]);
    }
}
