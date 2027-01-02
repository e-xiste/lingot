import type { PageConfig } from 'next'
import { Credentials, type CredentialsProps } from '@/components/credentials'
import { screen } from '@/components/layout'
import { publicPage } from '@/lib/page'
import { checkPassword } from '@/lib/password'
import { openSession } from '@/lib/session'
import { findCredentials } from '@/lib/store'
import { parseText } from '@/lib/validation'

export const config: PageConfig = { unstable_runtimeJS: false }

export const getServerSideProps = publicPage<CredentialsProps>({
  load: async (_ctx, failure) => ({
    page: { error: failure?.message ?? null, typed: failure?.values.email ?? '' },
  }),
  actions: {
    login: async ({ req, res }, form) => {
      const email = parseText(form.get('email'), 254)
      const account = email ? await findCredentials(email) : undefined
      if (!(await checkPassword(account?.password_hash, form.get('password') ?? '')) || !account) {
        return { failure: 'Adresse ou mot de passe incorrect.' }
      }
      await openSession(req, res, req.cookies, account.id)
      return { redirect: '/' }
    },
  },
})

export default screen<CredentialsProps>(
  () => 'Connexion',
  (props) => <Credentials {...props} kind="login" heading="Connexion" submit="Se connecter" />,
)
