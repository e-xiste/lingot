import { createHash, randomBytes } from 'node:crypto'
import type { IncomingMessage, ServerResponse } from 'node:http'
import { sql } from './db'

export type User = { id: number; email: string }
type Cookies = Partial<Record<string, string>>

const SESSION = 'session'
const VISITOR = 'visitor'
const DAYS = 30

const newToken = () => randomBytes(32).toString('base64url')
// Jetons aléatoires de 256 bits : un SHA-256 simple suffit, la base n'en garde que l'empreinte.
const digest = (token: string) => createHash('sha256').update(token).digest()

function setCookie(req: IncomingMessage, res: ServerResponse, name: string, value: string, maxAge?: number) {
  const secure = req.headers['x-forwarded-proto'] === 'https' ? '; Secure' : ''
  const age = maxAge === undefined ? '' : `; Max-Age=${maxAge}`
  res.appendHeader('Set-Cookie', `${name}=${value}; Path=/; HttpOnly; SameSite=Lax${age}${secure}`)
}

export async function sessionUser(cookies: Cookies): Promise<User | null> {
  const token = cookies[SESSION]
  if (!token) return null
  const [user] = await sql<User[]>`
    select u.id, u.email from sessions s join users u on u.id = s.user_id
    where s.token_hash = ${digest(token)} and s.expires_at > now()`
  return user ?? null
}

export async function openSession(req: IncomingMessage, res: ServerResponse, cookies: Cookies, userId: number) {
  const token = newToken()
  const previous = cookies[SESSION]
  await sql`
    with cleanup as (
      delete from sessions where expires_at < now() or token_hash = ${previous ? digest(previous) : null}
    )
    insert into sessions (token_hash, user_id, expires_at)
    values (${digest(token)}, ${userId}, now() + make_interval(days => ${DAYS}))`
  setCookie(req, res, SESSION, token, DAYS * 86400)
}

export async function closeSession(req: IncomingMessage, res: ServerResponse, cookies: Cookies) {
  const token = cookies[SESSION]
  if (token) await sql`delete from sessions where token_hash = ${digest(token)}`
  setCookie(req, res, SESSION, '', 0)
}

/** Jeton anti-CSRF : dérivé du cookie de session, ou d'un cookie de visiteur
 *  tant que personne n'est connecté (le formulaire de connexion est protégé aussi). */
export function csrfToken(req: IncomingMessage, res: ServerResponse, cookies: Cookies): string {
  let secret = cookies[SESSION] || cookies[VISITOR]
  if (!secret) {
    secret = newToken()
    setCookie(req, res, VISITOR, secret)
  }
  return digest(`csrf:${secret}`).toString('base64url')
}

export async function createApiToken(userId: number): Promise<string> {
  const token = newToken()
  await sql`insert into api_tokens (token_hash, user_id) values (${digest(token)}, ${userId})`
  return token
}

export async function apiUserId(req: IncomingMessage): Promise<number | null> {
  const token = /^Bearer +(\S+) *$/i.exec(req.headers.authorization ?? '')?.[1]
  if (!token) return null
  const [row] = await sql<{ user_id: number }[]>`
    select user_id from api_tokens where token_hash = ${digest(token)}`
  return row?.user_id ?? null
}
