-- Atlas : schéma et chargement. Exécuté par `run.sh import` (psql, superutilisateur du conteneur).
\set ON_ERROR_STOP on
SET client_min_messages = warning;
SET work_mem = '512MB';
SET maintenance_work_mem = '1GB';
SET max_parallel_maintenance_workers = 4;

CREATE EXTENSION IF NOT EXISTS pg_trgm;

DROP TABLE IF EXISTS corrections, count_cache, suggest_prefix, cities, countries, meta, raw_cities, raw_countries CASCADE;

CREATE UNLOGGED TABLE raw_countries (code text, name text, region text, population bigint, area bigint);
CREATE UNLOGGED TABLE raw_cities (id integer, country text, name text, population bigint, lat double precision, lon double precision);

COPY raw_countries FROM '/tmp/atlas-import/countries.csv' WITH (FORMAT csv, HEADER true, ENCODING 'UTF8');
COPY raw_cities FROM '/tmp/atlas-import/cities.csv' WITH (FORMAT csv, HEADER true, ENCODING 'UTF8');

-- Villes : rangs précalculés dans chaque ordre (global : r_*, par pays : c_*).
-- pd = population décroissante, pa = croissante, na = nom croissant, nd = nom décroissant ; égalité : id croissant.
CREATE TABLE cities AS
SELECT id, country::char(2) AS country, name, lower(name) COLLATE "C" AS lname, population, lat, lon,
       row_number() OVER (ORDER BY population DESC, id)::int AS r_pd,
       row_number() OVER (ORDER BY population ASC, id)::int AS r_pa,
       row_number() OVER (ORDER BY name COLLATE "C" ASC, id)::int AS r_na,
       row_number() OVER (ORDER BY name COLLATE "C" DESC, id)::int AS r_nd,
       row_number() OVER (PARTITION BY country ORDER BY population DESC, id)::int AS c_pd,
       row_number() OVER (PARTITION BY country ORDER BY population ASC, id)::int AS c_pa,
       row_number() OVER (PARTITION BY country ORDER BY name COLLATE "C" ASC, id)::int AS c_na,
       row_number() OVER (PARTITION BY country ORDER BY name COLLATE "C" DESC, id)::int AS c_nd
FROM raw_cities
ORDER BY population DESC, id;

ALTER TABLE cities ADD PRIMARY KEY (id);
CREATE UNIQUE INDEX cities_r_pd ON cities (r_pd);
CREATE UNIQUE INDEX cities_r_pa ON cities (r_pa);
CREATE UNIQUE INDEX cities_r_na ON cities (r_na);
CREATE UNIQUE INDEX cities_r_nd ON cities (r_nd);
CREATE UNIQUE INDEX cities_c_pd ON cities (country, c_pd);
CREATE UNIQUE INDEX cities_c_pa ON cities (country, c_pa);
CREATE UNIQUE INDEX cities_c_na ON cities (country, c_na);
CREATE UNIQUE INDEX cities_c_nd ON cities (country, c_nd);
CREATE INDEX cities_lname ON cities (lname);
CREATE INDEX cities_lname_trgm ON cities USING gin (lname gin_trgm_ops);

CREATE TABLE countries AS
SELECT r.code::char(2) AS code, r.name, r.region, r.population, r.area,
       coalesce(s.n, 0)::int AS city_count, coalesce(s.pop, 0)::bigint AS city_pop
FROM raw_countries r
LEFT JOIN (SELECT country, count(*) AS n, sum(population) AS pop FROM cities GROUP BY country) s ON s.country = r.code;
ALTER TABLE countries ADD PRIMARY KEY (code);

CREATE TABLE meta (k text PRIMARY KEY, v bigint NOT NULL);
INSERT INTO meta VALUES ('city_count', (SELECT count(*) FROM cities)),
                        ('version', (extract(epoch FROM clock_timestamp()) * 1000)::bigint);

-- Suggestions : les 10 villes les plus peuplées pour chaque préfixe de 1 à 3 caractères.
CREATE TABLE suggest_prefix (prefix text COLLATE "C" PRIMARY KEY, ids int[] NOT NULL);
INSERT INTO suggest_prefix
SELECT p, array_agg(id ORDER BY r_pd)
FROM (SELECT p, id, r_pd, row_number() OVER (PARTITION BY p ORDER BY r_pd) AS rn
      FROM (SELECT left(lname, l) AS p, id, r_pd FROM cities, generate_series(1, 3) AS l
            WHERE char_length(lname) >= l) x) y
WHERE rn <= 10
GROUP BY p;

-- Cache des comptes avec `q` (les villes ne changent qu'à l'import).
CREATE UNLOGGED TABLE count_cache (q text COLLATE "C" NOT NULL, country text NOT NULL, n int NOT NULL, PRIMARY KEY (q, country));

CREATE TABLE corrections (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    city_id int NOT NULL REFERENCES cities (id),
    field text NOT NULL,
    value text NOT NULL,
    comment text NOT NULL DEFAULT '',
    observed_on date,
    created_at timestamptz NOT NULL DEFAULT date_trunc('second', now()),
    owner text NOT NULL
);
CREATE INDEX corrections_city ON corrections (city_id, created_at DESC, id DESC);

DROP TABLE raw_cities, raw_countries;
VACUUM ANALYZE cities;
VACUUM ANALYZE countries;
VACUUM ANALYZE suggest_prefix;
