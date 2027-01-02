// Cycle commun à toutes les pages : session, CSRF, action du formulaire, lecture.
// Un formulaire se poste à l'adresse de sa propre page ; le champ caché `do`
// porte « action » ou « action:identifiant ». Un envoi accepté redirige (303),
// un envoi refusé réaffiche la page avec son message et la saisie (422).
import type { GetServerSideProps, GetServerSidePropsContext } from 'next'
import { readBody } from './http'
import { csrfToken, sessionUser, type User } from './session'
import { parseId } from './validation'

export type Shell = { email: string | null; csrf: string }
export type Failure = { message: string; values: Record<string, string> }
export type PageProps<P> = Shell & ({ status: number } | { page: P })

type Context<U> = GetServerSidePropsContext & { user: U }
type Loaded<P> = { page: P } | { status: 400 | 403 | 404 }
/** `show` réaffiche la page sans redirection, pour ce qui ne se montre qu'une fois. */
type Acted = { redirect: string } | { failure: string } | { show: true } | { status: 400 | 403 | 404 }

type Definition<P, U> = {
  load: (ctx: Context<U>, failure: Failure | null) => Promise<Loaded<P>>
  actions?: Record<string, (ctx: Context<U>, form: URLSearchParams, target: number | null) => Promise<Acted>>
}

function isCrossSite({ headers }: GetServerSidePropsContext['req']): boolean {
  if (headers['sec-fetch-site'] === 'cross-site') return true
  const { origin } = headers
  if (!origin) return false
  return !URL.canParse(origin) || new URL(origin).host !== (headers['x-forwarded-host'] ?? headers.host)
}

function handle<P, U extends User | null>(
  definition: Definition<P, U>,
  admit: (user: User | null) => user is U & (User | null),
): GetServerSideProps<PageProps<P>> {
  return async (base) => {
    const { req, res } = base
    const user = await sessionUser(req.cookies)
    if (!admit(user)) return { redirect: { destination: '/login', statusCode: 303 } }

    const ctx: Context<U> = { ...base, user }
    const shell: Shell = { email: user?.email ?? null, csrf: csrfToken(req, res, req.cookies) }
    const stop = (status: number) => {
      res.statusCode = status
      return { props: { ...shell, status } }
    }

    let failure: Failure | null = null
    if (req.method === 'POST') {
      const body = await readBody(req)
      if (body === null) return stop(413)
      const form = new URLSearchParams(body)
      if (isCrossSite(req) || form.get('csrf') !== shell.csrf) return stop(403)

      const [name = '', target] = (form.get('do') ?? '').split(':')
      const actions = definition.actions ?? {}
      if (!Object.hasOwn(actions, name)) return stop(400)
      const result = await actions[name]!(ctx, form, parseId(target))
      if ('redirect' in result) return { redirect: { destination: result.redirect, statusCode: 303 } }
      if ('status' in result) return stop(result.status)
      if ('failure' in result) {
        form.delete('csrf')
        form.delete('password')
        failure = { message: result.failure, values: Object.fromEntries(form) }
        res.statusCode = 422
      }
    } else if (req.method !== 'GET' && req.method !== 'HEAD') {
      res.setHeader('Allow', 'GET, HEAD, POST')
      return stop(405)
    }

    const loaded = await definition.load(ctx, failure)
    return 'status' in loaded ? stop(loaded.status) : { props: { ...shell, page: loaded.page } }
  }
}

/** Page réservée à un utilisateur connecté. */
export const userPage = <P>(definition: Definition<P, User>) =>
  handle<P, User>(definition, (user): user is User => user !== null)

/** Page ouverte à tous. */
export const publicPage = <P>(definition: Definition<P, User | null>) =>
  handle<P, User | null>(definition, (user): user is User | null => true)
