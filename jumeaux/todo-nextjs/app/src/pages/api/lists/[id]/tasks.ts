import { api, ApiError, sendJson } from '@/lib/api'
import { nextCursor, parseFilter } from '@/lib/filter'
import { readBody } from '@/lib/http'
import { createTask, listAccess, listTasks } from '@/lib/store'
import { canWrite, isDate, isPriority, parseId, parseText } from '@/lib/validation'

export const config = { api: { bodyParser: false } }

function parseJson(body: string): Record<string, unknown> {
  try {
    const value: unknown = JSON.parse(body)
    if (typeof value === 'object' && value !== null && !Array.isArray(value)) return value as Record<string, unknown>
  } catch {}
  throw new ApiError(400, 'invalid_json')
}

export default api({
  GET: async (req, res, userId) => {
    const id = parseId(req.query.id)
    if (id === null) throw new ApiError(404)
    const filter = parseFilter(req.query)
    // Droit et tâches partent ensemble ; sans droit, les tâches lues sont jetées.
    const [list, page] = await Promise.all([listAccess(userId, id), filter && listTasks(id, filter)])
    if (!list) throw new ApiError(404)
    if (!page) throw new ApiError(400, 'invalid_filter')
    sendJson(res, 200, { rows: page.tasks, next_cursor: nextCursor(page.next) })
  },

  POST: async (req, res, userId) => {
    const id = parseId(req.query.id)
    const list = id === null ? null : await listAccess(userId, id)
    if (!list) throw new ApiError(404)
    if (!canWrite(list.role)) throw new ApiError(403)

    const body = await readBody(req)
    if (body === null) throw new ApiError(413)
    const { title: rawTitle, due = null, priority = 'normal' } = parseJson(body)
    const title = parseText(rawTitle, 200)
    if (title === null) throw new ApiError(400, 'invalid_title')
    if (due !== null && !isDate(due)) throw new ApiError(400, 'invalid_due')
    if (!isPriority(priority)) throw new ApiError(400, 'invalid_priority')

    const taskId = await createTask(list.id, { title, due, priority })
    if (taskId === null) throw new ApiError(404)
    sendJson(res, 201, { id: taskId })
  },
})
