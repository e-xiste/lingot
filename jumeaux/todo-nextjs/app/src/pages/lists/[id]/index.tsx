import type { PageConfig } from 'next'
import type { ReactNode } from 'react'
import { Form, FormError, PrioritySelect } from '@/components/form'
import { screen } from '@/components/layout'
import { listUrl, nextCursor, parseFilter } from '@/lib/filter'
import { userPage, type Failure } from '@/lib/page'
import {
  createTask, deleteList, deleteTask, listAccess, listTags, listTasks, renameList, setDone,
  type Access, type Tag, type Task,
} from '@/lib/store'
import { NAME_ERROR, readTask } from '@/lib/task-form'
import { canWrite, isPriority, parseId, parseText } from '@/lib/validation'

export const config: PageConfig = { unstable_runtimeJS: false }

type Props = {
  list: Access
  tasks: Task[]
  tags: Tag[]
  done: boolean | null
  tagId: number | null
  /** Adresse de la page telle qu'affichée, filtres et curseur compris. */
  here: string
  next: string | null
  failure: Failure | null
}

type Ctx = { user: { id: number }; params?: { id?: string | string[] } }

/** La liste, si l'utilisateur y a un droit suffisant ; sinon le statut du refus. */
async function demand({ user, params }: Ctx, allowed: (access: Access) => boolean) {
  const id = parseId(params?.id)
  const list = id === null ? null : await listAccess(user.id, id)
  if (!list) return { status: 404 as const }
  return allowed(list) ? list : { status: 403 as const }
}

const writer = (list: Access) => canWrite(list.role)
const owner = (list: Access) => list.role === 'owner'

export const getServerSideProps = userPage<Props>({
  load: async ({ user, params, query, resolvedUrl }, failure) => {
    const id = parseId(params?.id)
    if (id === null) return { status: 404 }
    const filter = parseFilter(query)
    if (filter === null) return (await listAccess(user.id, id)) ? { status: 400 } : { status: 404 }
    const [list, { tasks, next }, tags] = await Promise.all([
      listAccess(user.id, id), listTasks(id, filter), listTags(id),
    ])
    if (!list) return { status: 404 }
    const { done, tagId } = filter
    return {
      page: {
        list, tasks, tags, failure,
        done: done ?? null,
        tagId: tagId ?? null,
        here: resolvedUrl,
        next: next && listUrl(id, { done, tagId, cursor: nextCursor(next) }),
      },
    }
  },
  actions: {
    create: async (ctx, form) => {
      const list = await demand(ctx, writer)
      if ('status' in list) return list
      const task = readTask(form)
      if (typeof task === 'string') return { failure: task }
      return (await createTask(list.id, task)) === null ? { status: 404 } : { redirect: listUrl(list.id, {}) }
    },
    done: (ctx, _form, taskId) => toggle(ctx, taskId, true),
    reopen: (ctx, _form, taskId) => toggle(ctx, taskId, false),
    delete: async (ctx, _form, taskId) => {
      const list = await demand(ctx, writer)
      if ('status' in list) return list
      if (taskId === null || !(await deleteTask(list.id, taskId)).count) return { status: 404 }
      return { redirect: ctx.resolvedUrl }
    },
    rename: async (ctx, form) => {
      const list = await demand(ctx, owner)
      if ('status' in list) return list
      const name = parseText(form.get('name'), 200)
      if (name === null) return { failure: NAME_ERROR }
      await renameList(list.id, name)
      return { redirect: ctx.resolvedUrl }
    },
    remove: async (ctx) => {
      const list = await demand(ctx, owner)
      if ('status' in list) return list
      await deleteList(list.id)
      return { redirect: '/' }
    },
  },
})

async function toggle(ctx: Ctx & { resolvedUrl: string }, taskId: number | null, done: boolean) {
  const list = await demand(ctx, writer)
  if ('status' in list) return list
  if (taskId === null || !(await setDone(list.id, taskId, done)).count) return { status: 404 as const }
  return { redirect: ctx.resolvedUrl }
}

function FilterLink({ href, active, children }: { href: string; active: boolean; children: ReactNode }) {
  return <a href={href} aria-current={active ? 'page' : undefined}>{children}</a>
}

export default screen<Props>(({ list }) => list.name, ({ list, tasks, tags, done, tagId, here, next, failure, csrf }) => {
  const writable = canWrite(list.role)
  const owned = list.role === 'owner'
  const tag = tagId ?? undefined
  const typed = failure?.values.do === 'create' ? failure.values : {}
  return (
    <>
      <div className="heading">
        <h1 data-testid="list-name">{list.name}</h1>
        {owned && <a href={`/lists/${list.id}/share`} data-testid="share-link">Partager</a>}
      </div>
      <FormError message={failure?.message} />
      {writable && (
        <Form action={here} csrf={csrf} run="create" className="bar" label="Nouvelle tâche">
          <label className="grow">
            Nouvelle tâche
            <input name="title" defaultValue={typed.title} required data-testid="new-task-title" />
          </label>
          <label>
            Échéance
            <input type="date" name="due" defaultValue={typed.due} data-testid="new-task-due" />
          </label>
          <label>
            Priorité
            <PrioritySelect testId="new-task-priority" value={isPriority(typed.priority) ? typed.priority : 'normal'} />
          </label>
          <button data-testid="new-task-submit">Ajouter</button>
        </Form>
      )}
      <nav className="filters" aria-label="Filtres">
        <FilterLink href={listUrl(list.id, { tagId: tag })} active={done === null}>Toutes</FilterLink>
        <FilterLink href={listUrl(list.id, { tagId: tag, done: false })} active={done === false}>Ouvertes</FilterLink>
        <FilterLink href={listUrl(list.id, { tagId: tag, done: true })} active={done === true}>Terminées</FilterLink>
      </nav>
      {tags.length > 0 && (
        <nav className="filters tags" aria-label="Étiquettes">
          {tags.map(({ id, name }) => (
            <a
              key={id}
              className="tag"
              href={listUrl(list.id, { done: done ?? undefined, tagId: id })}
              aria-current={id === tagId ? 'page' : undefined}
              data-testid="tag-filter"
              data-tag-id={id}
            >{name}</a>
          ))}
          {tagId !== null && <a href={listUrl(list.id, { done: done ?? undefined })}>Retirer le filtre</a>}
        </nav>
      )}
      {tasks.length === 0 && <p className="empty">Aucune tâche à afficher.</p>}
      {/* Cinquante lignes par page : elles se stylent par leur place, sans classe,
          car chaque attribut se paie au rendu. */}
      <ul className="rows tasks">
        {tasks.map((task) => (
          <li key={task.id} data-testid="task-row" data-task-id={task.id} data-done={task.done ? 'true' : 'false'}>
            <span data-testid="task-title">{task.title}</span>
            {task.tags.map((item) => <span key={item.id} className="tag" data-testid="task-tag">{item.name}</span>)}
            <span data-testid="task-due">{task.due}</span>
            <span className={task.priority === 'high' ? 'high' : undefined} data-testid="task-priority">{task.priority}</span>
            <a href={`/tasks/${task.id}`} data-testid="task-edit-link">{writable ? 'Modifier' : 'Voir'}</a>
            {writable && (
              <>
                <Form action={here} csrf={csrf} run={`${task.done ? 'reopen' : 'done'}:${task.id}`}>
                  <button data-testid="task-toggle">{task.done ? 'Rouvrir' : 'Terminer'}</button>
                </Form>
                <Form action={here} csrf={csrf} run={`delete:${task.id}`}>
                  <button data-testid="task-delete">Supprimer</button>
                </Form>
              </>
            )}
          </li>
        ))}
      </ul>
      {next && <p className="pager"><a href={next} data-testid="next-page">Page suivante</a></p>}
      {owned && (
        <section className="card">
          <h2>Gérer la liste</h2>
          <Form action={here} csrf={csrf} run="rename" className="bar">
            <label>
              Nom de la liste
              <input name="name" defaultValue={failure?.values.do === 'rename' ? failure.values.name : list.name} required data-testid="rename-list-name" />
            </label>
            <button data-testid="rename-list-submit">Renommer</button>
          </Form>
          <Form action={here} csrf={csrf} run="remove">
            <button className="danger" data-testid="delete-list">Supprimer la liste et ses tâches</button>
          </Form>
        </section>
      )}
    </>
  )
})
