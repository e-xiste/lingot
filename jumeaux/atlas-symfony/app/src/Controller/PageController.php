<?php

namespace App\Controller;

use App\Atlas\Atlas;
use App\Atlas\CityQuery;
use App\Infra\Csrf;
use App\Infra\Text;
use Symfony\Component\HttpFoundation\Cookie;
use Symfony\Component\HttpFoundation\RedirectResponse;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpKernel\Exception\NotFoundHttpException;
use Symfony\Component\Routing\Attribute\Route;
use Twig\Environment;

final class PageController
{
    private const FIELDS = ['name' => 'Nom', 'population' => 'Population', 'country' => 'Pays'];
    private const TABS = ['overview', 'figures', 'corrections'];
    private const FLASH = 'atlas_flash';

    public function __construct(private readonly Atlas $atlas, private readonly Environment $twig, private readonly Csrf $csrf)
    {
    }

    private function render(string $template, array $vars = [], int $status = 200): Response
    {
        return new Response($this->twig->render($template, $vars), $status);
    }

    private function cityOr404(string $id): array
    {
        $n = (int) $id;
        $city = ($n > 0 && $n <= 2147483647) ? $this->atlas->city($n) : null;
        if (null === $city) {
            throw new NotFoundHttpException('Ville inconnue');
        }

        return $city;
    }

    #[Route('/', methods: ['GET'])]
    public function home(): Response
    {
        return $this->render('home.html.twig', [
            'countries' => $this->atlas->topCountries(5),
            'cities' => $this->atlas->topCities(5),
            'names' => $this->atlas->countries(),
        ]);
    }

    #[Route('/countries', methods: ['GET'])]
    public function countries(): Response
    {
        return $this->render('countries.html.twig', ['countries' => $this->atlas->countries()]);
    }

    #[Route('/countries/{code}', methods: ['GET'])]
    public function country(string $code): Response
    {
        $country = $this->atlas->country($code);
        if (null === $country) {
            throw new NotFoundHttpException('Pays inconnu');
        }
        $top = $this->atlas->countryTop($code, 10);

        return $this->render('country.html.twig', [
            'c' => $country,
            'top' => $top,
            'max' => max(1, ...array_map(static fn ($r) => $r['population'], $top ?: [['population' => 1]])),
        ]);
    }

    #[Route('/cities', methods: ['GET'])]
    public function cities(Request $request): Response
    {
        $countries = $this->atlas->countries();
        $cq = CityQuery::from($request->query->all(), $countries);
        $count = 0;
        $rows = [];
        if (null === $cq->error) {
            $count = $this->atlas->count($cq);
            $offset = ($cq->page - 1) * $cq->size;
            $rows = $offset < $count ? $this->atlas->rows($cq, $offset, $cq->size) : [];
        }
        $last = max(1, (int) ceil($count / $cq->size));

        return $this->render('cities.html.twig', [
            'cq' => $cq,
            'count' => $count,
            'rows' => $rows,
            'last' => $last,
            'countries' => $countries,
            'options' => $this->atlas->countryOptions($cq->country),
        ], null === $cq->error ? 200 : 400);
    }

    #[Route('/cities/{id}', requirements: ['id' => '[0-9]{1,10}'], methods: ['GET'])]
    public function city(Request $request, string $id): Response
    {
        $n = (int) $id;
        $city = ($n > 0 && $n <= 2147483647) ? $this->atlas->cityPage($n, $this->csrf->ownerKey($this->csrf->ensureOwner($request))) : null;
        if (null === $city) {
            throw new NotFoundHttpException('Ville inconnue');
        }
        $tab = $request->query->get('tab', 'overview');
        if (!\in_array($tab, self::TABS, true)) {
            $tab = 'overview';
        }
        $flash = $request->cookies->get(self::FLASH);
        $response = $this->cityPage($request, $city, $tab, [], null, 200, (string) $city['id'] === $flash);
        if (null !== $flash) {
            $response->headers->clearCookie(self::FLASH, '/cities/'.$city['id']);
        }

        return $response;
    }

    private function cityPage(Request $request, array $city, string $tab, array $form, ?string $error, int $status, bool $toast = false): Response
    {
        $owner = $this->csrf->ensureOwner($request);
        $response = $this->render('city.html.twig', [
            'city' => $city,
            'tab' => $tab,
            'share' => $city['city_pop'] > 0 ? $city['population'] * 100 / $city['city_pop'] : 0.0,
            'corrections' => $city['corrections'] ?? $this->atlas->corrections($city['id'], $this->csrf->ownerKey($owner)),
            'fields' => self::FIELDS,
            'form' => $form + ['field' => 'name', 'value' => '', 'comment' => '', 'date' => ''],
            'error' => $error,
            'token' => $this->csrf->token($owner),
            'today' => gmdate('Y-m-d'),
            'toast' => $toast,
        ], $status);
        $response->headers->set('Cache-Control', 'no-store, private');

        return $this->csrf->attachCookie($request, $response);
    }

    #[Route('/cities/{id}/corrections', requirements: ['id' => '[0-9]{1,10}'], methods: ['POST'])]
    public function propose(Request $request, string $id): Response
    {
        $city = $this->cityOr404($id);
        $owner = $this->csrf->check($request);
        if (null === $owner) {
            return $this->render('refused.html.twig', [], 403);
        }
        $in = $request->request->all();
        $form = [];
        foreach (['field', 'value', 'comment', 'date'] as $k) {
            $form[$k] = \is_string($in[$k] ?? null) ? $in[$k] : '';
        }
        $error = $this->validate($in, $clean);
        if (null !== $error) {
            return $this->cityPage($request, $city, 'corrections', $form, $error, 422);
        }
        $this->atlas->addCorrection($city['id'], $clean['field'], $clean['value'], $clean['comment'], $clean['date'], $this->csrf->ownerKey($owner));
        $response = new RedirectResponse('/cities/'.$city['id'].'?tab=corrections', 303);
        $response->headers->setCookie(Cookie::create(self::FLASH, (string) $city['id'], time() + 300, '/cities/'.$city['id'], null, $request->isSecure(), true, false, Cookie::SAMESITE_LAX));

        return $response;
    }

    /** Règles 3.3 ; rend le message d'erreur, ou null et les valeurs nettoyées. */
    private function validate(array $in, ?array &$clean): ?string
    {
        foreach (['value', 'comment', 'date'] as $k) {
            if (\is_string($in[$k] ?? null) && str_contains($in[$k], "\0")) {
                return 'Le texte saisi contient un caractère interdit (octet nul).';
            }
        }
        $field = $in['field'] ?? null;
        if (!\is_string($field) || !isset(self::FIELDS[$field])) {
            return 'Choisissez le champ à corriger : nom, population ou pays.';
        }
        $value = Text::clean($in['value'] ?? '');
        if (null === $value || '' === $value || Text::len($value) > 100) {
            return 'La valeur proposée doit compter de 1 à 100 caractères.';
        }
        if ('population' === $field && (1 !== preg_match('/^[0-9]+$/', $value) || \strlen(ltrim($value, '0')) > 8)) {
            return 'La population doit être un entier de 0 à 99 999 999, écrit en chiffres.';
        }
        if ('country' === $field && null === $this->atlas->country($value)) {
            return 'Le pays proposé doit être un code de pays connu (deux lettres majuscules).';
        }
        $comment = Text::clean($in['comment'] ?? '');
        if (null === $comment || Text::len($comment) > 500) {
            return 'Le commentaire doit compter au plus 500 caractères.';
        }
        $date = Text::clean($in['date'] ?? '');
        if (null === $date) {
            return 'La date de constat est invalide.';
        }
        if ('' !== $date) {
            if (1 !== preg_match('/^([0-9]{4})-([0-9]{2})-([0-9]{2})$/', $date, $m) || !checkdate((int) $m[2], (int) $m[3], (int) $m[1])) {
                return 'La date de constat doit s’écrire AAAA-MM-JJ.';
            }
            if ($date > gmdate('Y-m-d')) {
                return 'La date de constat ne peut pas être dans le futur.';
            }
        }
        $clean = ['field' => $field, 'value' => $value, 'comment' => $comment, 'date' => '' === $date ? null : $date];

        return null;
    }

    #[Route('/cities/{id}/corrections/{cid}/withdraw', requirements: ['id' => '[0-9]{1,10}', 'cid' => '[0-9]{1,18}'], methods: ['GET'])]
    public function withdrawPage(Request $request, string $id, string $cid): Response
    {
        $city = $this->cityOr404($id);
        $correction = $this->atlas->correction($city['id'], (int) $cid);
        if (null === $correction) {
            throw new NotFoundHttpException('Proposition inconnue');
        }
        $owner = $this->csrf->owner($request);
        if (null === $owner || !hash_equals($correction['owner'], $this->csrf->ownerKey($owner))) {
            return $this->render('refused.html.twig', [], 403);
        }
        $response = $this->render('withdraw.html.twig', [
            'city' => $city,
            'c' => $correction,
            'fields' => self::FIELDS,
            'token' => $this->csrf->token($owner),
        ]);
        $response->headers->set('Cache-Control', 'no-store, private');

        return $response;
    }

    #[Route('/cities/{id}/corrections/{cid}/withdraw', requirements: ['id' => '[0-9]{1,10}', 'cid' => '[0-9]{1,18}'], methods: ['POST'])]
    public function withdraw(Request $request, string $id, string $cid): Response
    {
        $city = $this->cityOr404($id);
        $owner = $this->csrf->check($request);
        if (null === $owner) {
            return $this->render('refused.html.twig', [], 403);
        }
        if (!$this->atlas->withdraw($city['id'], (int) $cid, $this->csrf->ownerKey($owner))) {
            if (null === $this->atlas->correction($city['id'], (int) $cid)) {
                throw new NotFoundHttpException('Proposition inconnue');
            }

            return $this->render('refused.html.twig', [], 403);
        }

        return new RedirectResponse('/cities/'.$city['id'].'?tab=corrections', 303);
    }

    #[Route('/about', methods: ['GET'])]
    public function about(): Response
    {
        return $this->render('about.html.twig');
    }

    #[Route('/theme', methods: ['POST'])]
    public function theme(Request $request): Response
    {
        $theme = $request->request->get('theme');
        if (!$this->csrf->sameOrigin($request)) {
            return $this->render('refused.html.twig', [], 403);
        }
        if (!\in_array($theme, ['light', 'dark', 'system'], true)) {
            return $this->render('refused.html.twig', [], 400);
        }
        $back = $request->request->get('back');
        if (!\is_string($back) || !str_starts_with($back, '/') || str_starts_with($back, '//') || str_contains($back, '\\')) {
            $back = '/';
        }
        $response = new RedirectResponse($back, 303);
        $response->headers->setCookie(Cookie::create('theme', $theme, time() + 400 * 86400, '/', null, $request->isSecure(), false, false, Cookie::SAMESITE_LAX));

        return $response;
    }
}
