// Démarre le serveur autonome de Next.js dans plusieurs processus qui partagent
// le même port, et relance ceux qui tombent.
import cluster from 'node:cluster'
import { availableParallelism } from 'node:os'

const server = new URL('../.next/standalone/server.js', import.meta.url)

if (cluster.isPrimary) {
  const count = Number(process.env.WEB_CONCURRENCY) || availableParallelism()
  let serving = false
  let stopping = false

  const stop = (status: number) => {
    stopping = true
    process.exitCode = status
    for (const worker of Object.values(cluster.workers ?? {})) worker?.process.kill('SIGTERM')
    // Les requêtes en cours ont dix secondes pour finir.
    setTimeout(() => process.exit(status), 10_000).unref()
  }

  cluster.on('listening', () => { serving = true })
  cluster.on('exit', (worker, code, signal) => {
    if (stopping) return
    console.error(`Processus ${worker.process.pid} arrêté (${signal ?? code}).`)
    // Rien n'a encore servi : port pris ou configuration fautive, relancer ne changerait rien.
    if (!serving) return stop(1)
    setTimeout(() => stopping || cluster.fork(), 1000)
  })
  process.on('SIGINT', () => stop(0))
  process.on('SIGTERM', () => stop(0))

  for (let i = 0; i < count; i++) cluster.fork()
} else {
  await import(server.href)
}
