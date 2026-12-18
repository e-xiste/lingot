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

    public function __construct(private readonly Connection $db)
    {
    }

    public function db(): Connection
    {
        return $this->db;
    }

    /** Recharge la liste des pays si un import a eu lieu depuis la dernière requête. */
    private function sync(): void
    {
        $meta = $this->db->fetchAllKeyValue('SELECT k, v FROM meta');
        $version = (int) ($meta['version'] ?? 0);
        if ($version === $this->version) {
            return;
        }
        $this->countries = [];
        $rows = $this->db->fetchAllAssociative('SELECT code, name, region, population, area, city_count, city_pop FROM countries ORDER BY name COLLATE "C", code');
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
    }

    /** @return array<string, array<string, mixed>> pays par ordre alphabétique, indexés par code */
    public function countries(): array
    {
        $this->sync();

        return $this->countries;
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
        return $this->cities($this->db->fetchAllAssociative('SELECT '.self::CITY_COLS.' FROM cities c WHERE c.r_pd <= ? ORDER BY c.r_pd', [$n]));
    }

    /** @return list<array<string, mixed>> les n villes les plus peuplées d'un pays */
    public function countryTop(string $code, int $n): array
    {
        return $this->cities($this->db->fetchAllAssociative('SELECT '.self::CITY_COLS.' FROM cities c WHERE c.country = ? AND c.c_pd <= ? ORDER BY c.c_pd', [$code, $n]));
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
        $n = $this->db->fetchOne('SELECT n FROM count_cache WHERE q = lower(?) AND country = ?', [$cq->q, $cq->country]);
        if (false !== $n) {
            return (int) $n;
        }
        $like = '%'.self::likeEscape($cq->q).'%';
        $n = '' === $cq->country
            ? (int) $this->db->fetchOne('SELECT count(*) FROM cities WHERE lname LIKE lower(?)', [$like])
            : (int) $this->db->fetchOne('SELECT count(*) FROM cities WHERE lname LIKE lower(?) AND country = ?', [$like, $cq->country]);
        $this->db->executeStatement('INSERT INTO count_cache (q, country, n) VALUES (lower(?), ?, ?) ON CONFLICT DO NOTHING', [$cq->q, $cq->country, $n]);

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
                $sql = 'SELECT '.self::CITY_COLS." FROM cities c WHERE c.r_$rank > ? AND c.r_$rank <= ? ORDER BY c.r_$rank";
                $args = [$offset, $offset + $limit];
            } else {
                $sql = 'SELECT '.self::CITY_COLS." FROM cities c WHERE c.country = ? AND c.c_$rank > ? AND c.c_$rank <= ? ORDER BY c.c_$rank";
                $args = [$cq->country, $offset, $offset + $limit];
            }
        } else {
            $like = '%'.self::likeEscape($cq->q).'%';
            if ('' === $cq->country) {
                $sql = 'SELECT '.self::CITY_COLS." FROM cities c WHERE c.lname LIKE lower(?) ORDER BY c.r_$rank LIMIT ? OFFSET ?";
                $args = [$like, $limit, $offset];
            } else {
                $sql = 'SELECT '.self::CITY_COLS." FROM cities c WHERE c.lname LIKE lower(?) AND c.country = ? ORDER BY c.c_$rank LIMIT ? OFFSET ?";
                $args = [$like, $cq->country, $limit, $offset];
            }
        }

        return $this->cities($this->db->fetchAllAssociative($sql, $args));
    }

    /** @return list<array<string, mixed>> au plus 10 villes dont le nom commence par $q */
    public function suggest(string $q): array
    {
        if (mb_strlen($q, 'UTF-8') <= 3) {
            $rows = $this->db->fetchAllAssociative('SELECT '.self::CITY_COLS.' FROM suggest_prefix s CROSS JOIN LATERAL unnest(s.ids) WITH ORDINALITY u(id, o) JOIN cities c ON c.id = u.id WHERE s.prefix = lower(?) ORDER BY u.o', [$q]);
        } else {
            $rows = $this->db->fetchAllAssociative('SELECT '.self::CITY_COLS.' FROM cities c WHERE c.lname LIKE lower(?) ORDER BY c.r_pd LIMIT 10', [self::likeEscape($q).'%']);
        }

        return $this->cities($rows);
    }

    public function city(int $id): ?array
    {
        $r = $this->db->fetchAssociative('SELECT '.self::CITY_COLS.', c.c_pd AS rank, co.name AS country_name, co.city_pop FROM cities c JOIN countries co ON co.code = c.country WHERE c.id = ?', [$id]);
        if (false === $r) {
            return null;
        }
        $r = $this->cities([$r])[0];
        $r['rank'] = (int) $r['rank'];
        $r['city_pop'] = (int) $r['city_pop'];

        return $r;
    }

    /** @return list<array<string, mixed>> */
    public function corrections(int $cityId, ?string $ownerKey): array
    {
        $rows = $this->db->fetchAllAssociative(
            'SELECT id, field, value, comment, observed_on, to_char(created_at AT TIME ZONE \'UTC\', \'YYYY-MM-DD"T"HH24:MI:SS"Z"\') AS created_at, owner = ? AS mine
             FROM corrections WHERE city_id = ? ORDER BY created_at DESC, id DESC',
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
        $r = $this->db->fetchAssociative('SELECT id, field, value, comment, owner FROM corrections WHERE id = ? AND city_id = ?', [$id, $cityId]);

        return false === $r ? null : $r;
    }

    public function addCorrection(int $cityId, string $field, string $value, string $comment, ?string $date, string $ownerKey): int
    {
        return (int) $this->db->fetchOne(
            'INSERT INTO corrections (city_id, field, value, comment, observed_on, owner) VALUES (?, ?, ?, ?, ?, ?) RETURNING id',
            [$cityId, $field, $value, $comment, $date, $ownerKey]
        );
    }

    public function withdraw(int $cityId, int $id, string $ownerKey): bool
    {
        return 1 === $this->db->executeStatement('DELETE FROM corrections WHERE id = ? AND city_id = ? AND owner = ?', [$id, $cityId, $ownerKey]);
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
