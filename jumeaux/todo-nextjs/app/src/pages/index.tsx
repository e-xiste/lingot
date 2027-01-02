import type { PageConfig } from 'next'
import { Form, FormError } from '@/components/form'
import { screen } from '@/components/layout'
import { userPage } from '@/lib/page'
import { createList, dashboard, type Summary } from '@/lib/store'
import { NAME_ERROR } from '@/lib/task-form'
import { parseText } from '@/lib/validation'

export const config: PageConfig = { unstable_runtimeJS: false }

type Props = { lists: Summary[]; error: string | null; typed: string }

export const getServerSideProps = userPage<Props>({
  load: async ({ user }, failure) => ({
    page: {
      lists: await dashboard(user.id),
      error: failure?.message ?? null,
      typed: failure?.values.name ?? '',
    },
  }),
  actions: {
    create: async ({ user }, form) => {
      const name = parseText(form.get('name'), 200)
      if (name === null) return { failure: NAME_ERROR }
      await createList(user.id, name)
      return { redirect: '/' }
    },
  },
})

export default screen<Props>(() => 'Mes listes', ({ lists, error, typed, csrf }) => (
  <>
    <h1>Mes listes</h1>
    <FormError message={error} />
    <Form action="/" csrf={csrf} run="create" className="bar">
      <label>
        Nouvelle liste
        <input name="name" defaultValue={typed} required data-testid="new-list-name" />
      </label>
      <button data-testid="new-list-submit">Créer</button>
    </Form>
    {lists.length === 0 && <p className="empty">Aucune liste pour l’instant. Créez la première ci-dessus.</p>}
    <ul className="rows">
      {lists.map((list) => (
        <li key={list.id} className="row" data-testid="dashboard-row" data-list-id={list.id}>
          <a className="grow" href={`/lists/${list.id}`} data-testid="list-link">{list.name}</a>
          <span className="count"><b data-testid="count-open">{list.open}</b> ouvertes</span>
          <span className={list.late ? 'count late' : 'count'}><b data-testid="count-late">{list.late}</b> en retard</span>
          <span className="count"><b data-testid="count-done">{list.done}</b> terminées</span>
        </li>
      ))}
    </ul>
  </>
))
