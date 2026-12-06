<?php

namespace App\Controller;

use App\Entity\User;
use App\Repository\UserRepository;
use App\Service\Validation;
use Doctrine\DBAL\Exception\UniqueConstraintViolationException;
use Doctrine\ORM\EntityManagerInterface;
use Symfony\Bundle\SecurityBundle\Security;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\PasswordHasher\Hasher\UserPasswordHasherInterface;
use Symfony\Component\Routing\Attribute\Route;
use Symfony\Component\Security\Http\Authentication\AuthenticationUtils;

final class SecurityController extends BaseController
{
    #[Route('/login', name: 'app_login', methods: ['GET', 'POST'])]
    public function login(AuthenticationUtils $utils): Response
    {
        if ($this->getUser()) {
            return $this->redirectToRoute('dashboard');
        }
        $error = $utils->getLastAuthenticationError();

        return $this->render('security/login.html.twig', [
            'email' => $utils->getLastUsername(),
            'error' => $error ? 'Adresse e-mail ou mot de passe incorrect.' : null,
        ]);
    }

    #[Route('/logout', name: 'app_logout', methods: ['GET', 'POST'])]
    public function logout(): never
    {
        throw new \LogicException('Handled by the firewall.');
    }

    #[Route('/signup', name: 'app_signup', methods: ['GET', 'POST'])]
    public function signup(Request $request, EntityManagerInterface $em, UserRepository $users, UserPasswordHasherInterface $hasher, Security $security): Response
    {
        $error = null;
        $email = '';
        if ($request->isMethod('POST')) {
            $this->checkCsrf($request);
            $email = (string) $request->request->get('email', '');
            $password = (string) $request->request->get('password', '');
            $valid = Validation::email($email);
            if (null === $valid) {
                $error = 'Adresse e-mail invalide.';
            } elseif (mb_strlen($password) < Validation::PASSWORD_MIN) {
                $error = 'Le mot de passe doit contenir au moins 8 caractères.';
            } elseif (\strlen($password) > 4096) {
                $error = 'Mot de passe trop long.';
            } elseif ($users->emailExists($valid)) {
                $error = 'Un compte utilise déjà cette adresse.';
            } else {
                $user = new User($valid);
                $user->setPassword($hasher->hashPassword($user, $password));
                try {
                    $em->persist($user);
                    $em->flush();
                    $security->login($user, 'form_login', 'main');

                    return $this->redirectToRoute('dashboard');
                } catch (UniqueConstraintViolationException) {
                    $error = 'Un compte utilise déjà cette adresse.';
                }
            }
        }

        return $this->render('security/signup.html.twig', ['email' => $email, 'error' => $error]);
    }
}
