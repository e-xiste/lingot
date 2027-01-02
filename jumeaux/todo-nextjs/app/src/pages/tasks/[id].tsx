import type { PageConfig } from 'next'
import { Form, FormError, PrioritySelect } from '@/components/form'
import { screen } from '@/components/layout'
import { userPage, type Failure } from '@/lib/page'
import { addTag, findTask, removeTag, updateTask } from '@/lib/store'
import { readTask } from '@/lib/task-form'
import { canWrite, isPriority, parseId, parseText } from '@/lib/validation'

export const config: PageConfig = { unstable_runtimeJS: false }

type Found = NonNullable<Awaited<ReturnType<typeof findTask>>>
type Props = { task: Found; failure: Failure | null }
type Ctx = { user: { id: number }; params?: { id?: string | string[] } }

async function readableTask({ user, params }: Ctx) {
  const id = parseId(params?.id)
  return (id === null ? null : await findTask(user.id, id)) ?? { status: 404 as const }
}

async function writableTask(ctx: Ctx) {
  const task = await readableTask(ctx)
  return 'status' in task || canWrite(task.role) ? task : { status: 403 as const }
}

export const getServerSideProps = userPage<Props>({
  load: async (ctx, failure) => {
    const task = await readableTask(ctx)
    return 'status' in task ? task : { page: { task, failure } }
  },
  actions: {
    edit: async (ctx, form) => {
      const task = await writableTask(ctx)
      if ('status' in task) return task
      const input = readTask(form)
      if (typeof input === 'string') return { failure: input }
      if (!(await updateTask(task.listId, task.id, input)).count) return { status: 404 }
      return { redirect: `/lists/${task.listId}` }
    },
    tag: async (ctx, form) => {
      const task = await writableTask(ctx)
      if ('status' in task) return task
      const name = parseText(form.get('name'), 50)
      if (name === null) return { failure: "Le nom de l'étiquette doit compter de 1 à 50 caractères." }
      const outcome = await addTag(task.listId, task.id, name)
      if (outcome === 'missing') return { status: 404 }
      if (outcome === 'full') return { failure: 'Une tâche porte vingt étiquettes au plus.' }
      return { redirect: `/tasks/${task.id}` }
    },
    untag: async (ctx, _form, tagId) => {
      const task = await writableTask(ctx)
      if ('status' in task) return task
      if (tagId === null) return { status: 400 }
      await removeTag(task.listId, task.id, tagId)
      return { redirect: `/tasks/${task.id}` }
    },
  },
})

export default screen<Props>(({ task }) => task.title, ({ task, failure, csrf }) => {
  const writable = canWrite(task.role)
  const here = `/tasks/${task.id}`
  const typed = failure?.values.do === 'edit' ? failure.values : {}
  const priority = typed.priority ?? task.priority
  return (
    <>
      <p><a href={`/lists/${task.listId}`}>{task.listName}</a></p>
      <h1 data-testid="task-title">{task.title}</h1>
      <p className="hint">{`${task.done ? 'Terminée' : 'Ouverte'} · échéance : ${task.due ?? 'aucune'} · priorité : ${task.priority}`}</p>
      <FormError message={failure?.message} />
      {writable && (
        <Form action={here} csrf={csrf} run="edit" className="bar" label="Modifier la tâche">
          <label className="grow">
            Titre
            <input name="title" defaultValue={typed.title ?? task.title} required data-testid="edit-title" />
          </label>
          <label>
            Échéance
            <input type="date" name="due" defaultValue={typed.due ?? task.due ?? ''} data-testid="edit-due" />
          </label>
          <label>
            Priorité
            <PrioritySelect testId="edit-priority" value={isPriority(priority) ? priority : task.priority} />
          </label>
          <button data-testid="edit-submit">Enregistrer</button>
        </Form>
      )}
      <section className="card">
        <h2>Étiquettes</h2>
        {task.tags.length === 0 && <p className="empty">Aucune étiquette.</p>}
        <ul className="tags">
          {task.tags.map((tag) => (
            <li key={tag.id} className="tag" data-testid="task-tag" data-tag-id={tag.id}>
              <span>{tag.name}</span>
              {writable && (
                <Form action={here} csrf={csrf} run={`untag:${tag.id}`}>
                  <button className="quiet" aria-label={`Retirer l’étiquette ${tag.name}`} data-testid="remove-tag">×</button>
                </Form>
              )}
            </li>
          ))}
        </ul>
        {writable && (
          <Form action={here} csrf={csrf} run="tag" className="bar">
            <label>
              Ajouter une étiquette
              <input name="name" defaultValue={failure?.values.do === 'tag' ? failure.values.name : undefined} required data-testid="add-tag-name" />
            </label>
            <button data-testid="add-tag-submit">Ajouter</button>
          </Form>
        )}
      </section>
    </>
  )
})
