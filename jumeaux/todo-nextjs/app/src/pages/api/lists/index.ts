import { api, sendJson } from '@/lib/api'
import { accessibleLists } from '@/lib/store'

export const config = { api: { bodyParser: false } }

export default api({
  GET: async (_req, res, userId) => {
    sendJson(res, 200, { rows: await accessibleLists(userId), next_cursor: null })
  },
})
