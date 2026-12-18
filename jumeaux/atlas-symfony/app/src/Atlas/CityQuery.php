<?php

namespace App\Atlas;

use App\Infra\Text;

/** Paramètres du tableau des villes (règles 3.2), communs à la page, à l'API et aux exports. */
final class CityQuery
{
    public const SORTS = ['name' => 'na', '-name' => 'nd', 'population' => 'pa', '-population' => 'pd'];
    public const SIZES = [25, 50, 100];

    public string $q = '';
    public string $country = '';
    public string $sort = '-population';
    public int $size = 25;
    public int $page = 1;
    public ?string $error = null;

    /**
     * @param array<string, mixed>  $query     paramètres bruts de l'URL
     * @param array<string, mixed>  $countries pays connus, indexés par code
     */
    public static function from(array $query, array $countries, bool $paging = true): self
    {
        $cq = new self();

        $q = Text::clean($query['q'] ?? null);
        if (null === $q) {
            return $cq->fail('Le terme de recherche est invalide.');
        }
        $cq->q = $q;
        if ('' !== $q && (Text::len($q) < 2 || Text::len($q) > 50)) {
            return $cq->fail('Le terme de recherche doit compter de 2 à 50 caractères.');
        }

        $country = $query['country'] ?? '';
        if (!\is_string($country)) {
            return $cq->fail('Le pays est invalide.');
        }
        $cq->country = $country;
        if ('' !== $country && !isset($countries[$country])) {
            return $cq->fail('Ce pays est inconnu.');
        }

        if (\array_key_exists('sort', $query)) {
            if (!\is_string($query['sort']) || !isset(self::SORTS[$query['sort']])) {
                return $cq->fail('Le tri demandé est invalide.');
            }
            $cq->sort = $query['sort'];
        }

        if (!$paging) {
            return $cq;
        }

        if (\array_key_exists('size', $query)) {
            $size = $query['size'];
            if (!\in_array($size, ['25', '50', '100'], true)) {
                return $cq->fail('La taille de page doit être 25, 50 ou 100.');
            }
            $cq->size = (int) $size;
        }

        if (\array_key_exists('page', $query)) {
            $page = $query['page'];
            if (!\is_string($page) || 1 !== preg_match('/^[0-9]+$/', $page) || 0 === (int) ltrim($page, '0')) {
                return $cq->fail('Le numéro de page doit être un entier supérieur ou égal à 1.');
            }
            $page = ltrim($page, '0');
            $cq->page = \strlen($page) > 9 ? 1_000_000_000 : (int) $page;
        }

        return $cq;
    }

    private function fail(string $message): self
    {
        $this->error = $message;

        return $this;
    }

    /** Paramètres d'URL de la vue courante, sans les valeurs par défaut. */
    public function params(array $override = []): array
    {
        $p = array_filter([
            'q' => $this->q,
            'country' => $this->country,
            'sort' => '-population' === $this->sort ? '' : $this->sort,
            'size' => 25 === $this->size ? '' : (string) $this->size,
            'page' => 1 === $this->page ? '' : (string) $this->page,
        ], static fn ($v) => '' !== $v);
        foreach ($override as $k => $v) {
            if (null === $v) {
                unset($p[$k]);
            } else {
                $p[$k] = (string) $v;
            }
        }

        return $p;
    }
}
