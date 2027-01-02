import type { IncomingMessage } from 'node:http'

const MAX_BODY = 64 * 1024

/** Corps de la requête en texte ; null s'il dépasse 64 Kio. */
export async function readBody(req: IncomingMessage): Promise<string | null> {
  const chunks: Buffer[] = []
  let size = 0
  for await (const chunk of req as AsyncIterable<Buffer>) {
    size += chunk.length
    // On lit la fin sans la garder, pour que le client reçoive bien la réponse.
    if (size <= MAX_BODY) chunks.push(chunk)
  }
  return size <= MAX_BODY ? Buffer.concat(chunks).toString('utf8') : null
}
