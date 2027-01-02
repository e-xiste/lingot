import type { Shell } from '@/lib/page'
import { Form, FormError } from './form'

export type CredentialsProps = { error: string | null; typed: string }

/** Formulaire adresse et mot de passe, commun à la connexion et à l'inscription. */
export function Credentials({ kind, heading, submit, hint, error, typed, csrf }: CredentialsProps & Shell & {
  kind: 'login' | 'signup'
  heading: string
  submit: string
  hint?: string
}) {
  return (
    <section className="card narrow">
      <h1>{heading}</h1>
      <FormError message={error} />
      <Form action={`/${kind}`} csrf={csrf} run={kind} className="stack">
        <label>
          Adresse e-mail
          <input type="email" name="email" defaultValue={typed} autoComplete="username" required data-testid={`${kind}-email`} />
        </label>
        <label>
          Mot de passe
          <input type="password" name="password" autoComplete={kind === 'login' ? 'current-password' : 'new-password'} required data-testid={`${kind}-password`} />
        </label>
        {hint && <p className="hint">{hint}</p>}
        <button data-testid={`${kind}-submit`}>{submit}</button>
      </Form>
      {kind === 'login'
        ? <p>Pas encore de compte ? <a href="/signup">S’inscrire</a></p>
        : <p>Déjà un compte ? <a href="/login">Se connecter</a></p>}
    </section>
  )
}
