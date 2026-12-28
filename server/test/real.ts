// What the tests over the real addon share: its build, a port, a wait and an end. The addon is the repo's
// release build, built here by cargo unless FERO_ADDON names one.
import net from 'node:net'
import { spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'
import { stopClient } from '../../client/src/live.ts'
import { settingsNow, stopShell } from '../shell.ts'

export const repo = fileURLToPath(new URL('../../', import.meta.url))
if (process.env['FERO_ADDON'] === undefined) {
  const built = spawnSync('cargo', ['build', '-q', '--release', '-p', 'node'], { cwd: repo, stdio: 'inherit' })
  if (built.status !== 0) throw new Error('cargo build -p node failed')
}

/** A port free on loopback now. */
export const port = (): Promise<number> => new Promise((ok, no) => {
  const s = net.createServer()
  s.once('error', no)
  s.listen(0, '127.0.0.1', () => {
    const a = s.address()
    s.close(() => { ok(typeof a === 'object' && a !== null ? a.port : 0) })
  })
})

/** Waits until `f()` holds, or fails after `ms`. */
export const until = async (what: string, f: () => boolean, ms = 20_000): Promise<void> => {
  const end = Date.now() + ms
  while (!f()) {
    if (Date.now() > end) throw new Error(`${what}: not within ${ms} ms`)
    await new Promise((ok) => { setTimeout(ok, 5) })
  }
}

/** Ends the server and the client this process runs, whatever they are in the middle of. */
export const endAll = (): void => {
  stopClient()
  if (settingsNow() !== null) stopShell()
}
