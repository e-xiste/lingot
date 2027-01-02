import type { PageConfig } from 'next'
import { Form, FormError } from '@/components/form'
import { screen } from '@/components/layout'
import { userPage, type Failure } from '@/lib/page'
import { addMember, listAccess, listMembers, removeMember, type Access, type Member } from '@/lib/store'
import { parseId, parseText } from '@/lib/validation'

export const config: PageConfig = { unstable_runtimeJS: false }

type Props = { list: Access; members: Member[]; failure: Failure | null }
type Ctx = { user: { id: number }; params?: { id?: string | string[] } }

async function ownedList({ user, params }: Ctx) {
  const id = parseId(params?.id)
  const list = id === null ? null : await listAccess(user.id, id)
  if (!list) return { status: 404 as const }
  return list.role === 'owner' ? list : { status: 403 as const }
}

export const getServerSideProps = userPage<Props>({
  load: async (ctx, failure) => {
    const list = await ownedList(ctx)
    return 'status' in list ? list : { page: { list, members: await listMembers(list.id), failure } }
  },
  actions: {
    invite: async (ctx, form) => {
      const list = await ownedList(ctx)
      if ('status' in list) return list
      const role = form.get('role')
      if (role !== 'read' && role !== 'write') return { failure: 'Le droit doit être read ou write.' }
      const email = parseText(form.get('email'), 254)
      const outcome = email ? await addMember(list.id, email, role) : 'unknown'
      if (outcome === 'unknown') return { failure: 'Aucun compte ne porte cette adresse.' }
      if (outcome === 'already') return { failure: 'Cette personne est déjà membre de la liste.' }
      return { redirect: `/lists/${list.id}/share` }
    },
    revoke: async (ctx, _form, userId) => {
      const list = await ownedList(ctx)
      if ('status' in list) return list
      if (userId === null || !(await removeMember(list.id, userId)).count) return { status: 404 }
      return { redirect: `/lists/${list.id}/share` }
    },
  },
})

const ROLES = { owner: 'propriétaire', write: 'lecture et écriture', read: 'lecture seule' }

export default screen<Props>(({ list }) => `Partage de ${list.name}`, ({ list, members, failure, csrf }) => {
  const here = `/lists/${list.id}/share`
  return (
    <>
      <p><a href={`/lists/${list.id}`}>Retour à la liste</a></p>
      <h1>{`Partage de ${list.name}`}</h1>
      <FormError message={failure?.message} />
      <Form action={here} csrf={csrf} run="invite" className="bar">
        <label className="grow">
          Adresse e-mail d’un compte existant
          <input type="email" name="email" defaultValue={failure?.values.email} required data-testid="share-email" />
        </label>
        <label>
          Droit
          <select name="role" defaultValue={failure?.values.role === 'write' ? 'write' : 'read'} data-testid="share-role-select">
            <option value="read">Lecture</option>
            <option value="write">Écriture</option>
          </select>
        </label>
        <button data-testid="share-submit">Partager</button>
      </Form>
      <ul className="rows">
        {members.map(({ userId, email, role }) => (
          <li key={userId} className="row" data-testid="share-row" data-user-email={email}>
            <span className="grow">{email}</span>
            <span className="hint">{ROLES[role]}</span>
            <span className="priority" data-testid="share-role">{role}</span>
            {role !== 'owner' && (
              <Form action={here} csrf={csrf} run={`revoke:${userId}`}>
                <button className="quiet danger" data-testid="share-revoke">Retirer</button>
              </Form>
            )}
          </li>
        ))}
      </ul>
    </>
  )
})
