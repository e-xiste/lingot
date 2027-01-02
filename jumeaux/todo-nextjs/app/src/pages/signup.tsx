import type { PageConfig } from 'next'
import { Credentials, type CredentialsProps } from '@/components/credentials'
import { screen } from '@/components/layout'
import { publicPage } from '@/lib/page'
import { hashPassword } from '@/lib/password'
import { openSession } from '@/lib/session'
import { createUser } from '@/lib/store'
import { parseEmail } from '@/lib/validation'

export const config: PageConfig = { unstable_runtimeJS: false }

export const getServerSideProps = publicPage<CredentialsProps>({
  load: async (_ctx, failure) => ({
    page: { error: failure?.message ?? null, typed: failure?.values.email ?? '' },
  }),
  actions: {
    signup: async ({ req, res }, form) => {
      const email = parseEmail(form.get('email'))
      if (!email) return { failure: "L'adresse e-mail n'est pas valide." }
      const password = form.get('password') ?? ''
      if ([...password].length < 8) return { failure: 'Le mot de passe doit compter au moins 8 caractères.' }
      const userId = await createUser(email, await hashPassword(password))
      if (userId === null) return { failure: 'Un compte existe déjà avec cette adresse.' }
      await openSession(req, res, req.cookies, userId)
      return { redirect: '/' }
    },
  },
})

export default screen<CredentialsProps>(
  () => 'Inscription',
  (props) => (
    <Credentials {...props} kind="signup" heading="Créer un compte" submit="S’inscrire" hint="8 caractères au moins." />
  ),
)
