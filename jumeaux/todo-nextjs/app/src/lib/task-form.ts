import type { TaskInput } from './store'
import { isDate, isPriority, parseText } from './validation'

export const TITLE_ERROR = 'Le titre doit compter de 1 à 200 caractères.'
export const NAME_ERROR = 'Le nom de la liste doit compter de 1 à 200 caractères.'

/** Tâche saisie dans un formulaire, ou le message de refus. */
export function readTask(form: URLSearchParams): TaskInput | string {
  const title = parseText(form.get('title'), 200)
  if (title === null) return TITLE_ERROR
  const due = form.get('due')?.trim() || null
  if (due !== null && !isDate(due)) return "L'échéance doit être une date existante, au format AAAA-MM-JJ."
  const priority = form.get('priority') ?? 'normal'
  if (!isPriority(priority)) return 'La priorité doit être low, normal ou high.'
  return { title, due, priority }
}
