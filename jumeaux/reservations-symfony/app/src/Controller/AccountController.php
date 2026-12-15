<?php

namespace App\Controller;

use App\Auth;
use App\Fmt;
use App\Outbox;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpKernel\Attribute\AsController;
use Symfony\Component\Routing\Attribute\Route;

#[AsController]
final class AccountController extends Web
{
    #[Route('/', methods: ['GET'])]
    public function home(Request $r): Response
    {
        return $this->page($r, 'home.html.twig', [
            'services' => $this->db->fetchAllAssociative('SELECT id, name, duration_min, price_cents FROM services WHERE active ORDER BY name COLLATE "C", id'),
        ]);
    }

    #[Route('/signup', methods: ['GET', 'POST'])]
    public function signup(Request $r): Response
    {
        $name = trim((string) $r->request->get('name', ''));
        $email = trim((string) $r->request->get('email', ''));
        $error = null;
        if ($r->isMethod('POST')) {
            $this->csrf($r);
            $password = (string) $r->request->get('password', '');
            if (!mb_check_encoding($name, 'UTF-8') || mb_strlen($name) < 1 || mb_strlen($name) > 100) {
                $error = 'Le nom doit compter de 1 à 100 caractères.';
            } elseif (!mb_check_encoding($email, 'UTF-8') || \strlen($email) > 200 || !preg_match('/^[^@\s]+@[^@\s]+\.[^@\s]+$/Du', $email)) {
                $error = 'Adresse e-mail invalide.';
            } elseif (mb_strlen($password) < 8) {
                $error = 'Le mot de passe doit compter au moins 8 caractères.';
            } else {
                $id = $this->db->fetchOne(
                    "INSERT INTO users (name, email, password_hash, role) VALUES (?, ?, ?, 'client') ON CONFLICT (lower(email)) DO NOTHING RETURNING id",
                    [$name, $email, Auth::hash($password)],
                );
                if (false !== $id) {
                    $res = $this->to('/bookings');
                    $res->headers->setCookie($this->auth->open($id));

                    return $res;
                }
                $error = 'Cette adresse e-mail a déjà un compte.';
            }
        }

        return $this->page($r, 'signup.html.twig', ['error' => $error, 'name' => $name, 'email' => $email]);
    }

    #[Route('/login', methods: ['GET', 'POST'])]
    public function login(Request $r): Response
    {
        $email = trim((string) $r->request->get('email', ''));
        $error = null;
        if ($r->isMethod('POST')) {
            $this->csrf($r);
            $password = (string) $r->request->get('password', '');
            $u = mb_check_encoding($email, 'UTF-8') ? $this->db->fetchAssociative('SELECT id, role, password_hash FROM users WHERE lower(email) = lower(?)', [$email]) : false;
            if (!$u) {
                Auth::verifyNothing($password);
            } elseif (Auth::verify($password, $u['password_hash'])) {
                if (Auth::needsRehash($u['password_hash'])) {
                    $this->db->executeStatement('UPDATE users SET password_hash = ? WHERE id = ?', [Auth::hash($password), $u['id']]);
                }
                $this->auth->close($r);
                $res = $this->to('client' === $u['role'] ? '/bookings' : '/staff/bookings');
                $res->headers->setCookie($this->auth->open($u['id']));

                return $res;
            }
            $error = 'Adresse e-mail ou mot de passe incorrect.';
        }

        return $this->page($r, 'login.html.twig', ['error' => $error, 'email' => $email]);
    }

    #[Route('/logout', methods: ['POST'])]
    public function logout(Request $r): Response
    {
        $this->need($r);
        $this->csrf($r);
        $this->auth->close($r);
        $res = $this->to('/login');
        $res->headers->clearCookie('sid');

        return $res;
    }

    #[Route('/forgot', methods: ['GET', 'POST'])]
    public function forgot(Request $r, Outbox $outbox): Response
    {
        $done = false;
        if ($r->isMethod('POST')) {
            $this->csrf($r);
            $email = trim((string) $r->request->get('email', ''));
            $u = mb_check_encoding($email, 'UTF-8') ? $this->db->fetchAssociative('SELECT id, email FROM users WHERE lower(email) = lower(?)', [$email]) : false;
            if ($u) {
                $token = Fmt::b64(random_bytes(32));
                $now = $this->clock->now();
                $this->db->transactional(function () use ($u, $token, $now, $outbox) {
                    $this->db->executeStatement('DELETE FROM reset_tokens WHERE user_id = ?', [$u['id']]);
                    $this->db->executeStatement('INSERT INTO reset_tokens (token, user_id, requested_at) VALUES (?, ?, ?)', [hash('sha256', $token), $u['id'], $now]);
                    $outbox->send('password_reset', $u['email'], null, 'Réinitialisation de votre mot de passe',
                        "Pour choisir un nouveau mot de passe, ouvrez ce lien, valable 60 minutes :\nhttp://localhost:8080/reset/".$token."\n", $now);
                });
            }
            $done = true;
        }

        return $this->page($r, 'forgot.html.twig', ['done' => $done]);
    }

    #[Route('/reset/{token}', methods: ['GET', 'POST'], requirements: ['token' => '[A-Za-z0-9_-]{1,200}'])]
    public function reset(Request $r, string $token): Response
    {
        $hash = hash('sha256', $token);
        $valid = fn (): bool => false !== $this->db->fetchOne('SELECT 1 FROM reset_tokens WHERE token = ? AND ? - requested_at < 3600', [$hash, $this->clock->now()]);
        if (!$valid()) {
            return $this->page($r, 'reset.html.twig', ['error' => 'Ce lien est inconnu, expiré ou déjà utilisé.', 'valid' => false]);
        }
        $error = null;
        if ($r->isMethod('POST')) {
            $this->csrf($r);
            $password = (string) $r->request->get('password', '');
            if (mb_strlen($password) < 8) {
                $error = 'Le mot de passe doit compter au moins 8 caractères.';
            } else {
                $newHash = Auth::hash($password);
                $ok = $this->db->transactional(function () use ($hash, $newHash) {
                    // La suppression rend l'identifiant du compte une seule fois : le lien ne sert qu'une fois.
                    $uid = $this->db->fetchOne('DELETE FROM reset_tokens WHERE token = ? AND ? - requested_at < 3600 RETURNING user_id', [$hash, $this->clock->now()]);
                    if (false === $uid) {
                        return false;
                    }
                    $this->db->executeStatement('UPDATE users SET password_hash = ? WHERE id = ?', [$newHash, $uid]);
                    $this->db->executeStatement('DELETE FROM sessions WHERE user_id = ?', [$uid]);

                    return true;
                });
                if ($ok) {
                    return $this->to('/login');
                }

                return $this->page($r, 'reset.html.twig', ['error' => 'Ce lien est inconnu, expiré ou déjà utilisé.', 'valid' => false]);
            }
        }

        return $this->page($r, 'reset.html.twig', ['error' => $error, 'valid' => true, 'token' => $token]);
    }

    #[Route('/settings', methods: ['GET', 'POST'])]
    public function settings(Request $r): Response
    {
        $u = $this->need($r);
        $token = null;
        if ($r->isMethod('POST')) {
            $this->csrf($r);
            $token = $this->auth->newApiToken($u['id']);
        }

        return $this->page($r, 'settings.html.twig', ['token' => $token]);
    }
}
