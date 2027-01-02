// Toutes les requêtes de l'application. Chaque lecture passe par `members` :
// pas d'appartenance à la liste, pas de ligne.
import { isDbError, sql } from './db'
import type { Priority, Role } from './validation'

export const PAGE_SIZE = 50
const TODAY_LIMIT = 200
const MAX_TAGS = 20

export type Tag = { id: number; name: string }
export type Access = { id: number; name: string; role: Role }
export type Task = { id: number; title: string; done: boolean; due: string | null; priority: Priority; tags: Tag[] }
export type Filter = { done?: boolean; tagId?: number; after?: Position }
export type Position = { due: string; id: number }
export type TaskInput = { title: string; due: string | null; priority: Priority }

// --- Comptes ---------------------------------------------------------------

export async function findCredentials(email: string) {
  const [row] = await sql<{ id: number; password_hash: string }[]>`
    select id, password_hash from users where lower(email) = lower(${email})`
  return row
}

/** Identifiant du compte créé ; null si l'adresse est déjà prise. */
export async function createUser(email: string, passwordHash: string): Promise<number | null> {
  const [row] = await sql<{ id: number }[]>`
    insert into users (email, password_hash) values (${email}, ${passwordHash})
    on conflict do nothing returning id`
  return row?.id ?? null
}

// --- Listes ----------------------------------------------------------------

export async function listAccess(userId: number, listId: number): Promise<Access | null> {
  const [row] = await sql<Access[]>`
    select l.id, l.name, m.role from members m join lists l on l.id = m.list_id
    where m.user_id = ${userId} and m.list_id = ${listId}`
  return row ?? null
}

export type Summary = { id: number; name: string; role: Role; open: number; late: number; done: number }

export const dashboard = (userId: number) => sql<Summary[]>`
  select l.id, l.name, m.role, c.open, c.late, c.done
  from members m
  join lists l on l.id = m.list_id
  cross join lateral (
    select count(*) filter (where not t.done)::int as open,
           count(*) filter (where not t.done and t.due < current_date)::int as late,
           count(*) filter (where t.done)::int as done
    from tasks t where t.list_id = m.list_id
  ) c
  where m.user_id = ${userId}
  order by l.name, l.id`

export const accessibleLists = (userId: number) => sql<Access[]>`
  select l.id, l.name, m.role from members m join lists l on l.id = m.list_id
  where m.user_id = ${userId} order by l.name, l.id`

export async function createList(userId: number, name: string): Promise<number> {
  const [row] = await sql<[{ list_id: number }]>`
    with list as (insert into lists (name) values (${name}) returning id)
    insert into members (list_id, user_id, role) select id, ${userId}, 'owner' from list
    returning list_id`
  return row.list_id
}

export const renameList = (listId: number, name: string) =>
  sql`update lists set name = ${name} where id = ${listId}`

export const deleteList = (listId: number) => sql`delete from lists where id = ${listId}`

export const listTags = (listId: number) => sql<Tag[]>`
  select id, name from tags where list_id = ${listId} order by name`

// --- Partage ---------------------------------------------------------------

export type Member = { userId: number; email: string; role: Role }

export const listMembers = (listId: number) => sql<Member[]>`
  select m.user_id as "userId", u.email, m.role from members m join users u on u.id = m.user_id
  where m.list_id = ${listId} order by m.role <> 'owner', u.email`

export async function addMember(listId: number, email: string, role: Role): Promise<'added' | 'unknown' | 'already'> {
  const user = await findCredentials(email)
  if (!user) return 'unknown'
  const added = await sql`
    insert into members (list_id, user_id, role) values (${listId}, ${user.id}, ${role})
    on conflict (user_id, list_id) do nothing`
  return added.count ? 'added' : 'already'
}

export const removeMember = (listId: number, userId: number) => sql`
  delete from members where list_id = ${listId} and user_id = ${userId} and role <> 'owner'`

// --- Tâches ----------------------------------------------------------------

const taskColumns = sql`
  t.id, t.title, t.done, nullif(t.due, 'infinity')::text as due, t.priority,
  coalesce((
    select json_agg(json_build_object('id', g.id, 'name', g.name) order by g.name)
    from task_tags x join tags g on g.id = x.tag_id where x.task_id = t.id
  ), '[]'::json) as tags`

/** Une page de tâches, et la position d'où lire la suivante. */
export async function listTasks(listId: number, filter: Filter) {
  const { done, tagId, after } = filter
  const rows = await sql<Task[]>`
    select ${taskColumns} from tasks t
    where t.list_id = ${listId}
      ${done === undefined ? sql`` : sql`and t.done = ${done}`}
      ${tagId === undefined ? sql`` : sql`and exists (select from task_tags f where f.task_id = t.id and f.tag_id = ${tagId})`}
      ${after === undefined ? sql`` : sql`and (t.due, t.id) > (${after.due}::text::date, ${after.id})`}
    order by t.due, t.id limit ${PAGE_SIZE + 1}`
  const tasks = rows.slice(0, PAGE_SIZE)
  const last = tasks.at(-1)
  const next: Position | null =
    rows.length > PAGE_SIZE && last ? { due: last.due ?? 'infinity', id: last.id } : null
  return { tasks, next }
}

export async function findTask(userId: number, taskId: number) {
  const [row] = await sql<(Task & { listId: number; listName: string; role: Role })[]>`
    select ${taskColumns}, l.id as "listId", l.name as "listName", m.role
    from tasks t
    join members m on m.list_id = t.list_id and m.user_id = ${userId}
    join lists l on l.id = t.list_id
    where t.id = ${taskId}`
  return row ?? null
}

export type DueTask = { id: number; title: string; due: string; listId: number; listName: string }

/** Ouvertes et échues, toutes listes confondues. Les 200 premières se choisissent
 *  dans l'index seul, liste par liste ; les titres ne se lisent qu'ensuite. */
export const dueTasks = (userId: number) => sql<DueTask[]>`
  select t.id, t.title, t.due::text as due, l.id as "listId", l.name as "listName"
  from (
    select c.id from members m
    cross join lateral (
      select t.id, t.due from tasks t
      where t.list_id = m.list_id and not t.done and t.due <= current_date
      order by t.due, t.id limit ${TODAY_LIMIT}
    ) c
    where m.user_id = ${userId}
    order by c.due, c.id limit ${TODAY_LIMIT}
  ) first
  join tasks t on t.id = first.id
  join lists l on l.id = t.list_id
  order by t.due, t.id`

/** Identifiant de la tâche ; null si la liste vient d'être supprimée. */
export async function createTask(listId: number, task: TaskInput): Promise<number | null> {
  try {
    const [row] = await sql<[{ id: number }]>`
      insert into tasks (list_id, title, due, priority)
      values (${listId}, ${task.title}, ${task.due ?? 'infinity'}::text::date, ${task.priority}) returning id`
    return row.id
  } catch (error) {
    if (isDbError(error, '23503')) return null
    throw error
  }
}

export const updateTask = (listId: number, taskId: number, task: TaskInput) => sql`
  update tasks set title = ${task.title}, due = ${task.due ?? 'infinity'}::text::date, priority = ${task.priority}
  where id = ${taskId} and list_id = ${listId}`

export const setDone = (listId: number, taskId: number, done: boolean) =>
  sql`update tasks set done = ${done} where id = ${taskId} and list_id = ${listId}`

export const deleteTask = (listId: number, taskId: number) =>
  sql`delete from tasks where id = ${taskId} and list_id = ${listId}`

// --- Étiquettes ------------------------------------------------------------

/** Pose une étiquette, créée au besoin. Le verrou sur la tâche tient la limite
 *  de vingt même si deux ajouts arrivent ensemble. */
export const addTag = (listId: number, taskId: number, name: string) =>
  sql.begin(async (tx): Promise<'added' | 'full' | 'missing'> => {
    const [task] = await tx`
      select id from tasks where id = ${taskId} and list_id = ${listId} for no key update`
    if (!task) return 'missing'
    const [state] = await tx<[{ held: number; already: boolean }]>`
      select count(*)::int as held, coalesce(bool_or(g.name = ${name}), false) as already
      from task_tags x join tags g on g.id = x.tag_id where x.task_id = ${taskId}`
    if (state.already) return 'added'
    if (state.held >= MAX_TAGS) return 'full'
    await tx`
      with tag as (
        insert into tags (list_id, name) values (${listId}, ${name})
        on conflict (list_id, name) do update set name = excluded.name returning id
      )
      insert into task_tags (task_id, tag_id) select ${taskId}, id from tag on conflict do nothing`
    return 'added'
  })

export const removeTag = (listId: number, taskId: number, tagId: number) => sql`
  delete from task_tags x using tasks t
  where x.task_id = ${taskId} and x.tag_id = ${tagId} and t.id = x.task_id and t.list_id = ${listId}`
