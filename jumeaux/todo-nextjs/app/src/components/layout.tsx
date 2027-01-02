import Head from 'next/head'
import type { ComponentType, ReactNode } from 'react'
import type { PageProps, Shell } from '@/lib/page'
import { Form } from './form'

const ERRORS: Record<number, [title: string, text: string]> = {
  400: ['Requête invalide', "L'adresse ou le formulaire contient une valeur inattendue."],
  403: ['Action refusée', "Vous n'avez pas ce droit, ou le formulaire a expiré : rechargez la page et recommencez."],
  404: ['Page introuvable', "Cette page n'existe pas, ou vous n'y avez pas accès."],
  405: ['Méthode refusée', "Cette page n'accepte pas ce type de requête."],
  413: ['Envoi trop lourd', 'Le formulaire dépasse la taille admise.'],
}

export function Layout({ title, email, csrf, children }: Shell & { title: string; children: ReactNode }) {
  return (
    <>
      <Head>
        <title>{`${title} · Todo`}</title>
        <link rel="icon" href="/favicon.svg" type="image/svg+xml" />
      </Head>
      <header className="top">
        <a className="brand" href="/">Todo</a>
        {email !== null && (
          <>
            <nav aria-label="Navigation principale">
              <a href="/">Listes</a>
              <a href="/today">Aujourd’hui</a>
              <a href="/settings">Réglages</a>
            </nav>
            <span className="who">{email}</span>
            <Form action="/logout" csrf={csrf} run="logout">
              <button className="quiet" data-testid="logout">Déconnexion</button>
            </Form>
          </>
        )}
      </header>
      <main>{children}</main>
    </>
  )
}

/** Habille le contenu d'une page, ou affiche l'erreur que la page a rendue. */
export function screen<P>(title: (page: P) => string, Content: ComponentType<P & Shell>) {
  return function Screen({ email, csrf, ...rest }: PageProps<P>) {
    if ('status' in rest) {
      const [heading, text] = ERRORS[rest.status] ?? ERRORS[404]!
      return (
        <Layout title={heading} email={email} csrf={csrf}>
          <h1>{heading}</h1>
          <p>{text}</p>
          <p><a href="/">Retour aux listes</a></p>
        </Layout>
      )
    }
    return (
      <Layout title={title(rest.page)} email={email} csrf={csrf}>
        <Content {...rest.page} email={email} csrf={csrf} />
      </Layout>
    )
  }
}
