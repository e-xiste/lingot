import type { PageConfig } from 'next'
import { Form } from '@/components/form'
import { screen } from '@/components/layout'
import { userPage } from '@/lib/page'
import { createApiToken } from '@/lib/session'

export const config: PageConfig = { unstable_runtimeJS: false }

type Props = { token: string | null }

// Le jeton s'affiche dans la réponse à l'envoi, et nulle part ailleurs : la base
// n'en garde que l'empreinte.
const fresh = new WeakMap<object, string>()

export const getServerSideProps = userPage<Props>({
  load: async ({ req }) => ({ page: { token: fresh.get(req) ?? null } }),
  actions: {
    token: async ({ req, user }) => {
      fresh.set(req, await createApiToken(user.id))
      return { show: true }
    },
  },
})

export default screen<Props>(() => 'Réglages', ({ token, email, csrf }) => (
  <>
    <h1>Réglages</h1>
    <p>Connecté avec l’adresse <b>{email}</b>.</p>
    <section className="card">
      <h2>Jeton d’API</h2>
      <p>Il donne à un programme l’accès à vos listes, dans l’en-tête <code>Authorization: Bearer</code>.</p>
      {token !== null && (
        <p className="notice">
          Copiez ce jeton maintenant, il ne sera plus affiché :
          <code data-testid="token-value">{token}</code>
        </p>
      )}
      <Form action="/settings" csrf={csrf} run="token">
        <button data-testid="create-token">Créer un jeton</button>
      </Form>
    </section>
  </>
))
