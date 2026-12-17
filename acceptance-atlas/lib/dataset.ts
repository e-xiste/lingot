import fs from 'node:fs';
import path from 'node:path';
import { DATA_DIR, cmpCodePoints, lowerSimple } from './env';

/**
 * Le jeu importé, relu dans les fichiers CSV : les attentes des tests en viennent (petit jeu).
 * Pour le grand jeu, seules les attentes précalculées de `<dossier>.cas.json` sont lues.
 */
export type Country = { code: string; name: string; region: string; population: number; area: number };
export type City = { id: number; country: string; name: string; population: number; lat: number; lon: number };
export type Sort = 'name' | '-name' | 'population' | '-population';
export type Query = { q?: string; country?: string; sort?: Sort };

export type Cases = {
  taille: string;
  total: number;
  big: string;
  few: string[];
  empty: string[];
  cities: Record<string, number>;
  propo: number[];
  // Grand jeu seulement.
  pages?: { params: Record<string, string>; count: number; ids: number[] }[];
  counts?: { params: Record<string, string>; count: number }[];
  exports?: { params: Record<string, string>; count: number; ids?: number[]; head?: number[] }[];
  suggest?: { q: string; ids: number[] }[];
  bigCountry?: { code: string; count: number; sum: number; top10: number[]; samples: { id: number; rank: number; share: number }[] };
  countryCounts?: Record<string, number>;
  topCities?: number[];
  topCountries?: string[];
  rare?: string;
};

export function parseCsv(text: string): string[][] {
  const rows: string[][] = [];
  let row: string[] = [];
  let i = 0;
  while (i < text.length) {
    let field = '';
    if (text[i] === '"') {
      for (i++; ; i++) {
        if (text[i] === '"') {
          if (text[i + 1] !== '"') break;
          i++;
        }
        field += text[i];
      }
      i++;
    } else {
      while (i < text.length && text[i] !== ',' && text[i] !== '\n' && text[i] !== '\r') field += text[i++];
    }
    row.push(field);
    if (text[i] === '\r') i++;
    if (text[i] === '\n' || i >= text.length) {
      rows.push(row);
      row = [];
    }
    i++;
  }
  return rows;
}

export const SORTS: Record<Sort, (a: City, b: City) => number> = {
  name: (a, b) => cmpCodePoints(a.name, b.name) || a.id - b.id,
  '-name': (a, b) => cmpCodePoints(b.name, a.name) || a.id - b.id,
  population: (a, b) => a.population - b.population || a.id - b.id,
  '-population': (a, b) => b.population - a.population || a.id - b.id,
};

export class Dataset {
  readonly cases: Cases;
  private _countries?: Country[];
  private _cities?: City[];
  private sorted = new Map<Sort, City[]>();

  constructor(readonly dir: string) {
    this.cases = JSON.parse(fs.readFileSync(`${dir.replace(/\/+$/, '')}.cas.json`, 'utf8'));
  }

  get countries(): Country[] {
    this._countries ??= parseCsv(fs.readFileSync(path.join(this.dir, 'countries.csv'), 'utf8')).slice(1)
      .map(([code, name, region, population, area]) => ({ code, name, region, population: Number(population), area: Number(area) }));
    return this._countries;
  }

  get cities(): City[] {
    if (!this._cities) {
      if (this.cases.total > 100_000) throw new Error('le grand jeu ne se relit pas : utiliser les cas précalculés');
      this._cities = parseCsv(fs.readFileSync(path.join(this.dir, 'cities.csv'), 'utf8')).slice(1)
        .map(([id, country, name, population, lat, lon]) => ({ id: Number(id), country, name, population: Number(population), lat: Number(lat), lon: Number(lon) }));
    }
    return this._cities;
  }

  country(code: string): Country {
    const c = this.countries.find((x) => x.code === code);
    if (!c) throw new Error(`pays ${code} absent du jeu`);
    return c;
  }

  city(keyOrId: string | number): City {
    const id = typeof keyOrId === 'number' ? keyOrId : this.cases.cities[keyOrId];
    const c = this.cities.find((x) => x.id === id);
    if (!c) throw new Error(`ville ${keyOrId} absente du jeu`);
    return c;
  }

  /** Pays par ordre alphabétique du nom (points de code). */
  countriesByName(): Country[] {
    return this.countries.slice().sort((a, b) => cmpCodePoints(a.name, b.name) || cmpCodePoints(a.code, b.code));
  }

  /** Résultat complet d'un filtre et d'un tri (3.2), sans pagination. */
  query({ q, country, sort = '-population' }: Query = {}): City[] {
    let list = this.sorted.get(sort);
    if (!list) this.sorted.set(sort, (list = this.cities.slice().sort(SORTS[sort])));
    const needle = q === undefined ? '' : lowerSimple(q.trim());
    return list.filter((c) => (!country || c.country === country) && (!needle || lowerSimple(c.name).includes(needle)));
  }

  page(query: Query, page = 1, size = 25): City[] {
    return this.query(query).slice((page - 1) * size, page * size);
  }

  /** Suggestions : préfixe en minuscules, population décroissante puis identifiant, au plus 10. */
  suggest(q: string): City[] {
    const needle = lowerSimple(q.trim());
    return this.query({ sort: '-population' }).filter((c) => lowerSimple(c.name).startsWith(needle)).slice(0, 10);
  }

  citiesOf(code: string): City[] {
    return this.query({ country: code, sort: '-population' });
  }

  /** Rang dans le pays (1 pour la plus peuplée, l'identifiant le plus petit d'abord à égalité). */
  rank(city: City): number {
    return this.citiesOf(city.country).findIndex((c) => c.id === city.id) + 1;
  }

  /** Part de la population urbaine du pays, en pour cent (non arrondie). */
  share(city: City): number {
    const sum = this.citiesOf(city.country).reduce((a, c) => a + c.population, 0);
    return (city.population / sum) * 100;
  }

  topCountries(): Country[] {
    return this.countries.slice().sort((a, b) => b.population - a.population).slice(0, 5);
  }

  topCities(): City[] {
    return this.query({ sort: '-population' }).slice(0, 5);
  }
}

let cached: Dataset | undefined;
export function dataset(): Dataset {
  cached ??= new Dataset(DATA_DIR);
  return cached;
}
