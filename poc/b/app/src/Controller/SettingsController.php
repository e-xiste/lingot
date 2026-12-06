<?php

namespace App\Controller;

use App\Service\TodoWriter;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\Routing\Attribute\Route;

final class SettingsController extends BaseController
{
    #[Route('/settings', name: 'settings', methods: ['GET'])]
    public function show(Request $request): Response
    {
        // The token is kept in the session only until this page shows it once.
        $token = $request->getSession()->remove('new_api_token');

        return $this->render('settings.html.twig', ['token' => \is_string($token) ? $token : null]);
    }

    #[Route('/settings/tokens', name: 'token_create', methods: ['POST'])]
    public function createToken(Request $request, TodoWriter $writer): Response
    {
        $this->checkCsrf($request);
        $request->getSession()->set('new_api_token', $writer->createToken($this->currentUser()));

        return $this->redirectToRoute('settings');
    }
}
