// Création du schéma et import des fichiers CSV.
//   node scripts/database.ts init             crée le schéma s'il manque
//   node scripts/database.ts import <dossier> remplace toutes les données
import { createReadStream } from 'node:fs'
import { access, readFile } from 'node:fs/promises'
import { join } from 'node:path'
import { Readable } from 'node:stream'
import { pipeline } from 'node:stream/promises'
import postgres from 'postgres'
import { hashPassword } from '../src/lib/password.ts'
import { parseCsv } from './csv.ts'

const SCHEMA = 'todo'
// L'import se prépare à côté, puis prend la place du schéma servi en une
// transaction : un fichier fautif laisse les données en place.
const STAGING = 'todo_import'

const FILES = {
  lists: 'id,name,created_at',
  members: 'id,list_id,user_id,role',
  tasks: 'id,list_id,title,done,due,priority,created_at',
  tags: 'id,list_id,name',
  task_tags: 'id,task_id,tag_id',
}

const url = process.env.DATABASE_URL
if (!url) throw new Error('DATABASE_URL manque')

const connect = (schema: string) =>
  postgres(url, { max: 4, onnotice: () => {}, connection: { search_path: schema, TimeZone: 'UTC' } })

const script = async (name: string) =>
  (await readFile(new URL(`../db/${name}.sql`, import.meta.url), 'utf8'))
    .replace(/--.*$/gm, '').split(';').map((text) => text.trim()).filter(Boolean)

async function init() {
  const sql = connect(SCHEMA)
  const [found] = await sql`select 1 from pg_namespace where nspname = ${SCHEMA}`
  if (!found) {
    const statements = [...(await script('tables')), ...(await script('constraints'))]
    await sql.begin(async (tx) => {
      await tx.unsafe(`create schema ${SCHEMA}`)
      for (const statement of statements) await tx.unsafe(statement)
    })
  }
  await sql.end()
}

async function importFolder(folder: string) {
  const started = performance.now()
  const step = (label: string) => console.log(`${((performance.now() - started) / 1000).toFixed(1)} s  ${label}`)
  const path = (table: string) => join(folder, `${table}.csv`)
  await Promise.all(['auth_user', ...Object.keys(FILES)].map((table) => access(path(table))))

  const sql = connect(STAGING)
  await sql.unsafe(`drop schema if exists ${STAGING} cascade`)
  await sql.unsafe(`create schema ${STAGING}`)
  for (const statement of await script('tables')) await sql.unsafe(statement)

  const constraints = await script('constraints')
  const isForeign = (statement: string) => statement.includes('foreign key')
  const addKeys = (table: string) =>
    Promise.all(constraints
      .filter((text) => !isForeign(text) && new RegExp(`^(alter table|create .*index \\w+ on) ${table}\\b`).test(text))
      .map((text) => sql.unsafe(text)))

  // Vidée dans la transaction qui la charge, une table se remplit sans journal
  // et avec des lignes déjà gelées (freeze).
  const load = async (table: string, columns: string, source: Readable) => {
    await sql.begin(async (tx) => {
      await tx.unsafe(`truncate ${table}`)
      // Un champ vide prend la valeur par défaut de sa colonne.
      const options = `format csv, header, freeze, null '\\N', default ''`
      await pipeline(source, await tx.unsafe(`copy ${table} (${columns}) from stdin (${options})`).writable())
    })
    await addKeys(table)
    step(table)
  }

  const loadUsers = async () => {
    const [header, ...rows] = parseCsv(await readFile(path('auth_user'), 'utf8'))
    if (header?.join() !== 'id,email,password') throw new Error('auth_user.csv : en-tête inattendu')
    // Quatre hachages à la fois : mis en file tous ensemble, ils retiendraient
    // le groupe de fils dont la lecture des autres fichiers a besoin.
    const lines: string[] = []
    const pending = rows.values()
    await Promise.all(Array.from({ length: 4 }, async () => {
      for (const [id, email = '', password = ''] of pending) {
        lines.push(`${id},"${email.replaceAll('"', '""')}","${await hashPassword(password)}"\n`)
      }
    }))
    await load('users', 'id,email,password_hash', Readable.from(['id,email,password_hash\n', ...lines]))
  }

  await Promise.all([
    loadUsers(),
    ...Object.entries(FILES).map(([table, columns]) => load(table, columns, createReadStream(path(table), { highWaterMark: 1 << 18 }))),
  ])

  // Les tables sans fichier (sessions, jetons) n'ont plus que leurs clés à recevoir.
  await Promise.all(['sessions', 'api_tokens'].map(addKeys))
  for (const text of constraints.filter(isForeign)) await sql.unsafe(text)
  for (const table of ['users', ...Object.keys(FILES)]) {
    await sql.unsafe(`select setval(pg_get_serial_sequence('${table}', 'id'), coalesce(max(id), 0) + 1, false) from ${table}`)
  }
  await Promise.all(['users', ...Object.keys(FILES)].map((table) => sql.unsafe(`vacuum (analyze) ${table}`)))
  step('clés étrangères et statistiques')

  await sql.begin(async (tx) => {
    await tx.unsafe(`drop schema if exists ${SCHEMA} cascade`)
    await tx.unsafe(`alter schema ${STAGING} rename to ${SCHEMA}`)
  })
  await sql.end()
  step('import terminé')
}

const [command, folder] = process.argv.slice(2)
if (command === 'init') await init()
else if (command === 'import' && folder) await importFolder(folder)
else {
  console.error('Usage : database.ts init | import <dossier>')
  process.exit(2)
}
