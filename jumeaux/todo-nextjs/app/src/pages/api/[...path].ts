import { api } from '@/lib/api'

export const config = { api: { bodyParser: false } }

/** Toute autre adresse de l'API : 404 en JSON. */
export default api({})
