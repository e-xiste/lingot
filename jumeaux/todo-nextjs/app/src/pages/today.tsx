import type { PageConfig } from 'next'
import { screen } from '@/components/layout'
import { userPage } from '@/lib/page'
import { dueTasks, type DueTask } from '@/lib/store'

export const config: PageConfig = { unstable_runtimeJS: false }

type Props = { tasks: DueTask[] }

export const getServerSideProps = userPage<Props>({
  load: async ({ user }) => ({ page: { tasks: await dueTasks(user.id) } }),
})

export default screen<Props>(() => 'Aujourd’hui', ({ tasks }) => (
  <>
    <h1>Aujourd’hui</h1>
    {tasks.length === 0 && <p className="empty">Rien d’échu : la journée est à vous.</p>}
    <ul className="rows">
      {tasks.map((task) => (
        <li key={task.id} className="row" data-testid="task-row" data-task-id={task.id}>
          <a className="grow" href={`/tasks/${task.id}`} data-testid="task-title">{task.title}</a>
          <span className="due" data-testid="task-due">{task.due}</span>
          <a className="list" href={`/lists/${task.listId}`} data-testid="task-list-name">{task.listName}</a>
        </li>
      ))}
    </ul>
  </>
))
