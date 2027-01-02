// Règles de saisie, communes aux formulaires et à l'API.

export const PRIORITIES = ['low', 'normal', 'high'] as const
export type Priority = (typeof PRIORITIES)[number]
export type Role = 'owner' | 'write' | 'read'

export const canWrite = (role: Role) => role !== 'read'

/** Texte sans blancs aux bords, de 1 à `max` caractères ; null s'il est refusé. */
export function parseText(value: unknown, max: number): string | null {
  if (typeof value !== 'string') return null
  const text = value.trim()
  if (text === '' || text.includes('\0')) return null
  return [...text].length <= max ? text : null
}

/** Date AAAA-MM-JJ qui existe au calendrier. */
export function isDate(value: unknown): value is string {
  if (typeof value !== 'string' || !/^\d{4}-\d{2}-\d{2}$/.test(value) || value < '0001') return false
  const date = new Date(`${value}T00:00:00Z`)
  return !Number.isNaN(date.getTime()) && date.toISOString().startsWith(value)
}

export const isPriority = (value: unknown): value is Priority =>
  PRIORITIES.includes(value as Priority)

export function parseEmail(value: unknown): string | null {
  const email = parseText(value, 254)
  return email && /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email) ? email.toLowerCase() : null
}

/** Identifiant entier d'une URL ou d'un formulaire ; null s'il est mal formé. */
export function parseId(value: unknown): number | null {
  if (typeof value !== 'string' || !/^[1-9]\d{0,9}$/.test(value)) return null
  const id = Number(value)
  return id <= 2147483647 ? id : null
}
