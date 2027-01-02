import type { PageConfig } from 'next'
import { Layout } from '@/components/layout'

export const config: PageConfig = { unstable_runtimeJS: false }

export default function ServerError() {
  return (
    <Layout title="Erreur" email={null} csrf="">
      <h1>Une erreur est survenue</h1>
      <p>Rien n’a été perdu. Réessayez dans un instant.</p>
      <p><a href="/">Retour aux listes</a></p>
    </Layout>
  )
}
