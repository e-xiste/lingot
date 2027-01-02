import type { NextApiRequest, NextApiResponse } from 'next'
import { apiUserId } from './session'

const CODES = {
  400: 'bad_request',
  401: 'unauthorized',
  403: 'forbidden',
  404: 'not_found',
  405: 'method_not_allowed',
  413: 'body_too_large',
  500: 'internal_error',
} as const

/** Erreur de l'API : arrête le traitement et devient `{"error": {"code": …}}`. */
export class ApiError extends Error {
  readonly status: keyof typeof CODES
  readonly code: string
  constructor(status: keyof typeof CODES, code: string = CODES[status]) {
    super(code)
    this.status = status
    this.code = code
  }
}

export function sendJson(res: NextApiResponse, status: number, body: unknown) {
  res.statusCode = status
  res.setHeader('Content-Type', 'application/json; charset=utf-8')
  res.setHeader('Cache-Control', 'no-store')
  res.end(JSON.stringify(body))
}

type Handler = (req: NextApiRequest, res: NextApiResponse, userId: number) => Promise<void>

/** Point d'entrée de l'API : jeton exigé, méthode connue, erreurs en JSON. */
export const api =
  (handlers: Record<string, Handler>) =>
  async (req: NextApiRequest, res: NextApiResponse): Promise<void> => {
    try {
      const userId = await apiUserId(req)
      if (userId === null) {
        res.setHeader('WWW-Authenticate', 'Bearer')
        throw new ApiError(401)
      }
      const handler = handlers[req.method === 'HEAD' ? 'GET' : (req.method ?? '')]
      if (!handler) {
        res.setHeader('Allow', Object.keys(handlers).join(', '))
        throw new ApiError(Object.keys(handlers).length ? 405 : 404)
      }
      await handler(req, res, userId)
    } catch (error) {
      if (!(error instanceof ApiError)) console.error(error)
      const known = error instanceof ApiError ? error : new ApiError(500)
      sendJson(res, known.status, { error: { code: known.code } })
    }
  }
