import postgres from 'postgres'

const url = process.env.DATABASE_URL
if (!url && process.env.NEXT_PHASE !== 'phase-production-build') {
  throw new Error('DATABASE_URL manque')
}

const connect = () =>
  postgres(url ?? '', {
    max: Number(process.env.DB_POOL ?? 5),
    idle_timeout: 0,
    max_lifetime: null,
    fetch_types: false,
    onnotice: () => {},
    // « Aujourd'hui » est la date UTC : current_date la donne dans ce fuseau.
    connection: { search_path: 'todo', TimeZone: 'UTC' },
  })

// En développement, le rechargement des modules ne doit pas ouvrir un nouveau groupe.
const store = globalThis as { sql?: ReturnType<typeof connect> }
export const sql = (store.sql ??= connect())

export const isDbError = (error: unknown, code: '23503' | '23505'): boolean =>
  error instanceof postgres.PostgresError && error.code === code
