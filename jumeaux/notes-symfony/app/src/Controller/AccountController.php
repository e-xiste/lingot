<?php

namespace App\Controller;

use App\Domain\Accounts;
use App\Domain\DomainError;
use App\Http\Gate;
use App\Http\Page;
use Symfony\Component\HttpFoundation\Cookie;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\Routing\Attribute\Route;
use Twig\Environment;

final class AccountController extends Page
{
    public function __construct(Environment $twig, private readonly Accounts $accounts)
    {
        parent::__construct($twig);
    }

    #[Route('/signup', methods: ['GET'])]
    public function signupForm(Request $request): Response
    {
        return $this->render($request, 'signup.html.twig');
    }

    #[Route('/signup', methods: ['POST'])]
    public function signup(Request $request): Response
    {
        try {
            $id = $this->accounts->signup($request->request->get('email'), $request->request->get('password'), $request->request->get('name'));
        } catch (DomainError $e) {
            return $this->render($request, 'signup.html.twig', [
                'error' => $e->getMessage(), 'email' => self::field($request, 'email'), 'name' => self::field($request, 'name'),
            ], 422);
        }

        return $this->open($id);
    }

    #[Route('/login', methods: ['GET'])]
    public function loginForm(Request $request): Response
    {
        return $this->render($request, 'login.html.twig');
    }

    #[Route('/login', methods: ['POST'])]
    public function login(Request $request): Response
    {
        try {
            $id = $this->accounts->login($request->request->get('email'), $request->request->get('password'));
        } catch (DomainError $e) {
            return $this->render($request, 'login.html.twig', ['error' => $e->getMessage(), 'email' => self::field($request, 'email')], 422);
        }

        return $this->open($id);
    }

    #[Route('/logout', methods: ['POST'])]
    public function logout(Request $request): Response
    {
        $this->accounts->closeSession((string) $request->cookies->get(Gate::COOKIE));
        $response = self::go('/login');
        $response->headers->clearCookie(Gate::COOKIE, '/', null, false, true, 'lax');

        return $response;
    }

    #[Route('/settings', methods: ['GET'])]
    public function settings(Request $request): Response
    {
        return $this->render($request, 'settings.html.twig');
    }

    #[Route('/settings/tokens', methods: ['POST'])]
    public function createToken(Request $request): Response
    {
        $token = $this->accounts->createApiToken(self::me($request)->id);
        $response = $this->render($request, 'settings.html.twig', ['token' => $token]);
        $response->headers->set('Cache-Control', 'no-store');

        return $response;
    }

    private function open(int $userId): Response
    {
        $response = self::go('/');
        $response->headers->setCookie(Cookie::create(Gate::COOKIE, $this->accounts->openSession($userId), 0, '/', null, false, true, false, Cookie::SAMESITE_LAX));

        return $response;
    }
}
