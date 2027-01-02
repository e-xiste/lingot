import { isDate, parseId } from './validation'
import type { Filter, Position } from './store'

const encodeCursor = (position: Position) =>
  Buffer.from(`${position.due === 'infinity' ? '' : position.due}.${position.id}`).toString('base64url')

function decodeCursor(cursor: string): Position | null {
  const [due = '', rawId, rest] = Buffer.from(cursor, 'base64url').toString('latin1').split('.')
  const id = parseId(rawId)
  if (id === null || rest !== undefined || (due !== '' && !isDate(due))) return null
  return { due: due || 'infinity', id }
}

type Query = Partial<Record<string, string | string[]>>

/** Paramètres done, tag_id et cursor ; null si l'un d'eux est mal formé.
 *  Un paramètre vide compte comme absent. */
export function parseFilter({ done, tag_id, cursor }: Query): Filter | null {
  const filter: Filter = {}
  if (done) {
    if (done !== 'true' && done !== 'false') return null
    filter.done = done === 'true'
  }
  if (tag_id) {
    const tagId = parseId(tag_id)
    if (tagId === null) return null
    filter.tagId = tagId
  }
  if (cursor) {
    const after = typeof cursor === 'string' ? decodeCursor(cursor) : null
    if (!after) return null
    filter.after = after
  }
  return filter
}

export const nextCursor = (next: Position | null) => (next ? encodeCursor(next) : null)

/** Adresse de la page d'une liste avec ses filtres. */
export function listUrl(listId: number, filter: { done?: boolean; tagId?: number; cursor?: string | null }): string {
  const query = new URLSearchParams()
  if (filter.done !== undefined) query.set('done', String(filter.done))
  if (filter.tagId !== undefined) query.set('tag_id', String(filter.tagId))
  if (filter.cursor) query.set('cursor', filter.cursor)
  const text = query.toString()
  return `/lists/${listId}${text && `?${text}`}`
}
