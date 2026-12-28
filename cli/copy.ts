// Loaded by Node's `--import` before the user's file in each server `fero run` starts
// (cli/DESIGN.md 2.3). It answers the run over Node's own channel to its parent: this server's
// health, a clean stop, and each of the user's files as it is loaded. It adds nothing to the
// server and never keeps it alive.
import { registerHooks } from 'node:module'
import { fileURLToPath } from 'node:url'
import { type Health, health, stopShell } from '../server/shell.ts'
import { GRACE } from '../server/spawn.ts'

/** What the run asks. */
export type Ask = { readonly ask: 'health', readonly id: number } | { readonly ask: 'stop' }

/** What a server says. */
export type Told = { readonly tell: 'health', readonly id: number, readonly health: Health | null } | { readonly tell: 'loaded', readonly file: string }

const tell = (t: Told): void => { if (process.connected) process.send?.(t) }

/** This server's health, or null before it has started. */
const now = (): Health | null => {
  try { return health() } catch { return null }
}

/** The user's own Ctrl-C when the file has one, else the server's stop. */
const stop = (): void => {
  if (process.emit('SIGINT', 'SIGINT')) return
  try { stopShell() } catch { /* not started */ }
  process.exit(0)
}

if (process.channel !== undefined) {
  process.on('message', (m: Ask) => {
    if (m.ask === 'health') tell({ tell: 'health', id: m.id, health: now() })
    else stop()
  })
  // The run is gone, killed hard: a server of its own must not outlive it.
  process.on('disconnect', () => {
    setTimeout(() => { process.exit(1) }, GRACE).unref()
    stop()
  })
  process.channel?.unref()
  registerHooks({
    load: (url, context, next) => {
      if (url.startsWith('file:') && !url.includes('/node_modules/')) tell({ tell: 'loaded', file: fileURLToPath(url) })
      return next(url, context)
    },
  })
}
