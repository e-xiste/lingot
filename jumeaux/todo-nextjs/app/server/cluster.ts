// Démarre le serveur autonome de Next.js dans plusieurs processus qui partagent
// le même port, et relance ceux qui tombent.
import cluster from 'node:cluster'
import { availableParallelism } from 'node:os'

const server = new URL('../.next/standalone/server.js', import.meta.url)

if (cluster.isPrimary) {
  const count = Number(process.env.WEB_CONCURRENCY) || availableParallelism()
  let stopping = false
  for (let i = 0; i < count; i++) cluster.fork()

  cluster.on('exit', (worker, code, signal) => {
    if (stopping) return
    console.error(`Processus ${worker.process.pid} arrêté (${signal ?? code}), relance.`)
    setTimeout(() => stopping || cluster.fork(), 1000)
  })
  for (const signal of ['SIGINT', 'SIGTERM'] as const) {
    process.on(signal, () => {
      stopping = true
      for (const worker of Object.values(cluster.workers ?? {})) worker?.process.kill('SIGTERM')
      // Les requêtes en cours ont dix secondes pour finir.
      setTimeout(() => process.exit(0), 10_000).unref()
    })
  }
} else {
  await import(server.href)
}
