import type { PageConfig } from 'next'
import { Layout } from '@/components/layout'

export const config: PageConfig = { unstable_runtimeJS: false }

export default function NotFound() {
  return (
    <Layout title="Page introuvable" email={null} csrf="">
      <h1>Page introuvable</h1>
      <p><a href="/">Retour aux listes</a></p>
    </Layout>
  )
}
