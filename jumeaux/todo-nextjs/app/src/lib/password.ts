import { hash, verify } from '@node-rs/argon2'

// Argon2id, coût minimal conseillé par l'OWASP : 19 Mio, 2 passes, 1 fil.
// Le même coût sert à l'inscription et à l'import.
const cost = { memoryCost: 19456, timeCost: 2, parallelism: 1 }

export const hashPassword = (password: string): Promise<string> => hash(password, cost)

let decoy: Promise<string> | undefined

/** Compte inconnu : on vérifie quand même un hachage, pour que la durée de la
 *  réponse ne dise pas si l'adresse existe. */
export async function checkPassword(stored: string | undefined, password: string): Promise<boolean> {
  decoy ??= hashPassword('compte-inconnu')
  const ok = await verify(stored ?? (await decoy), password)
  return stored !== undefined && ok
}
