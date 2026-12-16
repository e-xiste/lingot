<?php

namespace App\Http;

use App\Domain\User;
use Symfony\Component\HttpFoundation\RedirectResponse;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Twig\Environment;

/** Shared helpers of the HTML controllers. */
abstract class Page
{
    public function __construct(protected readonly Environment $twig)
    {
    }

    protected function render(Request $request, string $template, array $vars = [], int $status = 200): Response
    {
        $vars['me'] = $request->attributes->get('_me');

        return new Response($this->twig->render($template, $vars), $status);
    }

    protected static function me(Request $request): User
    {
        return $request->attributes->get('_me');
    }

    protected static function go(string $url): RedirectResponse
    {
        return new RedirectResponse($url, 303);
    }

    /** A form field as text ('' when missing or not a string). */
    protected static function field(Request $request, string $name): string
    {
        $v = $request->request->all()[$name] ?? '';

        return \is_string($v) ? $v : '';
    }

    /** Query string for the next page: the current parameters with a new cursor. */
    protected static function nextQuery(Request $request, ?string $next): ?string
    {
        if (null === $next) {
            return null;
        }
        $q = $request->query->all();
        $q['cursor'] = $next;

        return '?'.http_build_query($q);
    }

    protected static function query(Request $request, string $name): ?string
    {
        $v = $request->query->all()[$name] ?? null;

        return \is_string($v) ? $v : null;
    }
}
