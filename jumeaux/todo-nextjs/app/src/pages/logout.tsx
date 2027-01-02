import type { PageConfig } from 'next'
import { screen } from '@/components/layout'
import { publicPage } from '@/lib/page'
import { closeSession } from '@/lib/session'

export const config: PageConfig = { unstable_runtimeJS: false }

export const getServerSideProps = publicPage<{}>({
  load: async () => ({ status: 404 }),
  actions: {
    logout: async ({ req, res }) => {
      await closeSession(req, res, req.cookies)
      return { redirect: '/login' }
    },
  },
})

export default screen<{}>(() => 'Déconnexion', () => null)
