<?php

namespace App\Atlas;

use Doctrine\DBAL\Connection;

/** Accès aux données. Les villes et les pays ne changent qu'à l'import (repéré par meta.version). */
final class Atlas
{
    private const CITY_COLS = 'c.id, c.name, c.country, c.population, c.lat, c.lon';

    private int $version = -1;
    /** @var array<string, array<string, mixed>> */
    private array $countries = [];
    private int $cityCount = 0;
    private string $options = '';
    /** @var array<string, \PDOStatement> requêtes préparées une fois par worker, réutilisées d'une requête HTTP à l'autre */
    private array $stmts = [];
    private bool $generic = false;

    public function __construct(private readonly Connection $db)
    {
    }

    public function db(): Connection
    {
        return $this->db;
    }

    /**
     * Exécute une requête paramétrée sur PDO. $keep : requête à forme fixe, préparée une fois par worker et
     * réutilisée d'une requête HTTP à l'autre ; sinon préparée à chaque fois (plan adapté au motif LIKE).
     *
     * @return list<array<string, mixed>>
     */
    private function prepared(string $sql, array $params, bool $keep = true): array
    {
        $pdo = $this->db->getNativeConnection();
        if (!$this->generic) {
            // Plan générique pour les requêtes gardées : sans cela PostgreSQL replanifie à chaque exécution
            // (l'estimation d'un intervalle inconnu le pousse vers un plan sur mesure), 0,15 ms perdues par requête.
            $pdo->exec('SET plan_cache_mode = force_generic_plan');
            $this->generic = true;
        }
        $st = $keep ? ($this->stmts[$sql] ?? null) : null;
        if (null === $st) {
            $st = $pdo->prepare($sql);
            if ($keep) {
                $this->stmts[$sql] = $st;
            }
        }
        if (!$keep) {
            // Motif LIKE : plan sur mesure (index trigrammes ou parcours dans l'ordre du tri selon le motif).
            $pdo->exec('SET plan_cache_mode = force_custom_plan');
        }
        try {
            $st->execute(array_values($params));
            $rows = $st->fetchAll(\PDO::FETCH_ASSOC);
            $st->closeCursor();
        } finally {
            if (!$keep) {
                $pdo->exec('SET plan_cache_mode = force_generic_plan');
            }
        }

        return $rows;
    }

    private function one(string $sql, array $params, bool $keep = true): mixed
    {
        $r = $this->prepared($sql, $params, $keep)[0] ?? null;

        return null === $r ? false : reset($r);
    }

    /** Recharge la liste des pays si un import a eu lieu depuis la dernière requête. */
    private function sync(): void
    {
        // Le numéro de version est écrit par `run.sh import` dans un fichier partagé : pas d'aller-retour SQL.
        $file = $_SERVER['ATLAS_VERSION_FILE'] ?? null;
        if (\is_string($file) && '' !== $file) {
            $v = @file_get_contents($file);
            if (false !== $v && (int) $v === $this->version) {
                return;
            }
        }
        $meta = array_column($this->prepared('SELECT k, v FROM meta', [], false), 'v', 'k');
        $version = (int) ($meta['version'] ?? 0);
        if ($version === $this->version) {
            return;
        }
        $this->countries = [];
        $rows = $this->prepared('SELECT code, name, region, population, area, city_count, city_pop FROM countries ORDER BY name COLLATE "C", code', [], false);
        foreach ($rows as $r) {
            $r['code'] = trim($r['code']);
            $r['population'] = (int) $r['population'];
            $r['area'] = (int) $r['area'];
            $r['city_count'] = (int) $r['city_count'];
            $r['city_pop'] = (int) $r['city_pop'];
            $this->countries[$r['code']] = $r;
        }
        $this->cityCount = (int) ($meta['city_count'] ?? 0);
        $this->version = $version;
        $this->stmts = [];
        $this->options = '';
        foreach ($this->countries as $code => $c) {
            $this->options .= '<option value="'.htmlspecialchars($code).'">'.htmlspecialchars($c['name'], \ENT_QUOTES | \ENT_SUBSTITUTE, 'UTF-8').'</option>';
        }
    }

    /** @return array<string, array<string, mixed>> pays par ordre alphabétique, indexés par code */
    public function countries(): array
    {
        $this->sync();

        return $this->countries;
    }

    /** Options HTML du choix du pays (échappées une fois par import), avec le pays choisi. */
    public function countryOptions(string $selected): string
    {
        $this->sync();
        if ('' === $selected || !isset($this->countries[$selected])) {
            return $this->options;
        }

        $v = htmlspecialchars($selected);

        return str_replace('<option value="'.$v.'">', '<option value="'.$v.'" selected>', $this->options);
    }

    public function country(string $code): ?array
    {
        return $this->countries()[$code] ?? null;
    }

    /** @return list<array<string, mixed>> */
    public function topCountries(int $n): array
    {
        $all = array_values($this->countries());
        usort($all, static fn ($a, $b) => [$b['population'], $a['code']] <=> [$a['population'], $b['code']]);

        return \array_slice($all, 0, $n);
    }

    /** @return list<array<string, mixed>> */
    public function topCities(int $n): array
    {
        return $this->cities($this->prepared('SELECT '.self::CITY_COLS.' FROM cities c WHERE c.r_pd <= ?::int ORDER BY c.r_pd', [$n]));
    }

    /** @return list<array<string, mixed>> les n villes les plus peuplées d'un pays */
    public function countryTop(string $code, int $n): array
    {
        return $this->cities($this->prepared('SELECT '.self::CITY_COLS.' FROM cities c WHERE c.country = ?::char(2) AND c.c_pd <= ?::int ORDER BY c.c_pd', [$code, $n]));
    }

    public static function likeEscape(string $s): string
    {
        return addcslashes($s, '\\%_');
    }

    /** Nombre exact de villes pour le filtre courant. */
    public function count(CityQuery $cq): int
    {
        $this->sync();
        if ('' === $cq->q) {
            return '' === $cq->country ? $this->cityCount : $this->countries[$cq->country]['city_count'];
        }
        if (str_contains($cq->q, "\0")) {
            return 0; // texte littéral : aucun nom ne contient l'octet nul (que PDO tronquerait)
        }
        $key = $this->cacheKey('n', $cq->q, $cq->country);
        if (null !== $key && false !== ($n = apcu_fetch($key))) {
            return $n;
        }
        $n = $this->one('SELECT n FROM count_cache WHERE q = lower(?::text) AND country = ?::text', [$cq->q, $cq->country]);
        if (false !== $n) {
            $n = (int) $n;
            null !== $key && apcu_store($key, $n, 3600);

            return $n;
        }
        $like = '%'.self::likeEscape($cq->q).'%';
        $n = '' === $cq->country
            ? (int) $this->one('SELECT count(*) FROM cities WHERE lname LIKE lower(?::text)', [$like], false)
            : (int) $this->one('SELECT count(*) FROM cities WHERE lname LIKE lower(?::text) AND country = ?::char(2)', [$like, $cq->country], false);
        $this->prepared('INSERT INTO count_cache (q, country, n) VALUES (lower(?::text), ?::text, ?::int) ON CONFLICT DO NOTHING', [$cq->q, $cq->country, $n]);
        null !== $key && apcu_store($key, $n, 3600);

        return $n;
    }

    /**
     * Lignes de la vue : $offset lignes sautées, $limit lignes au plus.
     *
     * @return list<array<string, mixed>>
     */
    public function rows(CityQuery $cq, int $offset, int $limit): array
    {
        $rank = CityQuery::SORTS[$cq->sort];
        if ('' === $cq->q) {
            // Lecture d'intervalle sur le rang précalculé : coût constant, même pour une page lointaine.
            if ('' === $cq->country) {
                $sql = 'SELECT '.self::CITY_COLS." FROM cities c WHERE c.r_$rank > ?::int AND c.r_$rank <= ?::int ORDER BY c.r_$rank";
                $args = [$offset, $offset + $limit];
            } else {
                $sql = 'SELECT '.self::CITY_COLS." FROM cities c WHERE c.country = ?::char(2) AND c.c_$rank > ?::int AND c.c_$rank <= ?::int ORDER BY c.c_$rank";
                $args = [$cq->country, $offset, $offset + $limit];
            }
        } else {
            // Avec `q`, la requête parcourt l'index trigrammes : résultat gardé en mémoire partagée jusqu'au prochain import.
            if (str_contains($cq->q, "\0")) {
                return [];
            }
            $this->sync();
            $key = $this->cacheKey('r', $cq->q, $cq->country, $cq->sort, $offset, $limit);
            if (null !== $key && false !== ($rows = apcu_fetch($key))) {
                return $rows;
            }
            $like = '%'.self::likeEscape($cq->q).'%';
            if ('' === $cq->country) {
                $sql = 'SELECT '.self::CITY_COLS." FROM cities c WHERE c.lname LIKE lower(?::text) ORDER BY c.r_$rank LIMIT ?::int OFFSET ?::bigint";
                $args = [$like, $limit, $offset];
            } else {
                $sql = 'SELECT '.self::CITY_COLS." FROM cities c WHERE c.lname LIKE lower(?::text) AND c.country = ?::char(2) ORDER BY c.c_$rank LIMIT ?::int OFFSET ?::bigint";
                $args = [$like, $cq->country, $limit, $offset];
            }
            $rows = $this->cities($this->prepared($sql, $args, false));
            null !== $key && $limit <= 100 && apcu_store($key, $rows, 3600);

            return $rows;
        }

        return $this->cities($this->prepared($sql, $args));
    }

    private function cacheKey(string ...$parts): ?string
    {
        static $apcu = null;
        $apcu ??= \function_exists('apcu_enabled') && apcu_enabled();

        return $apcu ? 'atlas|'.$this->version.'|'.hash('xxh128', implode("\0", $parts)) : null;
    }

    /** @return list<array<string, mixed>> au plus 10 villes dont le nom commence par $q */
    public function suggest(string $q): array
    {
        if (str_contains($q, "\0")) {
            return [];
        }
        $this->sync();
        $key = $this->cacheKey('s', $q);
        if (null !== $key && false !== ($rows = apcu_fetch($key))) {
            return $rows;
        }
        if (mb_strlen($q, 'UTF-8') <= 3) {
            $rows = $this->prepared('SELECT '.self::CITY_COLS.' FROM suggest_prefix s CROSS JOIN LATERAL unnest(s.ids) WITH ORDINALITY u(id, o) JOIN cities c ON c.id = u.id WHERE s.prefix = lower(?::text) ORDER BY u.o', [$q]);
        } else {
            $rows = $this->prepared('SELECT '.self::CITY_COLS.' FROM cities c WHERE c.lname LIKE lower(?::text) ORDER BY c.r_pd LIMIT 10', [self::likeEscape($q).'%'], false);
        }

        $rows = $this->cities($rows);
        null !== $key && apcu_store($key, $rows, 3600);

        return $rows;
    }

    public function city(int $id): ?array
    {
        $r = $this->prepared('SELECT '.self::CITY_COLS.', c.c_pd AS rank, co.name AS country_name, co.city_pop FROM cities c JOIN countries co ON co.code = c.country WHERE c.id = ?::int', [$id])[0] ?? null;
        if (null === $r) {
            return null;
        }
        $r = $this->cities([$r])[0];
        $r['rank'] = (int) $r['rank'];
        $r['city_pop'] = (int) $r['city_pop'];

        return $r;
    }

    /** Ville et ses propositions (plus récentes d'abord) en une seule requête. */
    public function cityPage(int $id, string $ownerKey): ?array
    {
        $r = $this->prepared(
            'SELECT '.self::CITY_COLS.', c.c_pd AS rank, co.name AS country_name, co.city_pop,
               (SELECT coalesce(json_agg(json_build_object(\'id\', k.id, \'field\', k.field, \'value\', k.value, \'comment\', k.comment,
                         \'observed_on\', k.observed_on, \'created_at\', to_char(k.created_at AT TIME ZONE \'UTC\', \'YYYY-MM-DD"T"HH24:MI:SS"Z"\'),
                         \'mine\', k.owner = ?::text) ORDER BY k.created_at DESC, k.id DESC), \'[]\')
                FROM corrections k WHERE k.city_id = c.id) AS corrections
             FROM cities c JOIN countries co ON co.code = c.country WHERE c.id = ?::int',
            [$ownerKey, $id]
        )[0] ?? null;
        if (null === $r) {
            return null;
        }
        $corrections = json_decode($r['corrections'], true, 8, \JSON_THROW_ON_ERROR);
        $r = $this->cities([$r])[0];
        $r['rank'] = (int) $r['rank'];
        $r['city_pop'] = (int) $r['city_pop'];
        $r['corrections'] = $corrections;

        return $r;
    }

    /** @return list<array<string, mixed>> */
    public function corrections(int $cityId, ?string $ownerKey): array
    {
        $rows = $this->prepared(
            'SELECT id, field, value, comment, observed_on, to_char(created_at AT TIME ZONE \'UTC\', \'YYYY-MM-DD"T"HH24:MI:SS"Z"\') AS created_at, owner = ?::text AS mine
             FROM corrections WHERE city_id = ?::int ORDER BY created_at DESC, id DESC',
            [$ownerKey ?? '', $cityId]
        );
        foreach ($rows as &$r) {
            $r['id'] = (int) $r['id'];
            $r['mine'] = true === $r['mine'] || 't' === $r['mine'] || 1 === $r['mine'];
        }

        return $rows;
    }

    public function correction(int $cityId, int $id): ?array
    {
        return $this->prepared('SELECT id, field, value, comment, owner FROM corrections WHERE id = ?::bigint AND city_id = ?::int', [$id, $cityId])[0] ?? null;
    }

    public function addCorrection(int $cityId, string $field, string $value, string $comment, ?string $date, string $ownerKey): int
    {
        return (int) $this->one(
            'INSERT INTO corrections (city_id, field, value, comment, observed_on, owner) VALUES (?::int, ?::text, ?::text, ?::text, ?::date, ?::text) RETURNING id',
            [$cityId, $field, $value, $comment, $date, $ownerKey]
        );
    }

    public function withdraw(int $cityId, int $id, string $ownerKey): bool
    {
        return [] !== $this->prepared('DELETE FROM corrections WHERE id = ?::bigint AND city_id = ?::int AND owner = ?::text RETURNING id', [$id, $cityId, $ownerKey]);
    }

    /**
     * @param list<array<string, mixed>> $rows
     *
     * @return list<array<string, mixed>>
     */
    private function cities(array $rows): array
    {
        foreach ($rows as &$r) {
            $r['id'] = (int) $r['id'];
            $r['country'] = trim($r['country']);
            $r['population'] = (int) $r['population'];
            $r['lat'] = (float) $r['lat'];
            $r['lon'] = (float) $r['lon'];
        }

        return $rows;
    }

    /** Ville au format de l'API (annexe B). */
    public static function json(array $c): array
    {
        return ['id' => $c['id'], 'name' => $c['name'], 'country' => $c['country'], 'population' => $c['population'], 'lat' => $c['lat'], 'lon' => $c['lon']];
    }
}
