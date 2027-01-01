// What the tests over the real addon share: its build, a port, a dir, a wait and an end. The addon is the repo's
// release build, built here by cargo unless FERO_ADDON names one, and looked for where cargo put it.
import fs from 'node:fs'
import net from 'node:net'
import path from 'node:path'
import { spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'
import { stopClient } from '../../client/src/live.ts'
import { settingsNow, stopShell } from '../shell.ts'

export const repo = fileURLToPath(new URL('../../', import.meta.url))
if (process.env['FERO_ADDON'] === undefined) {
  const built = spawnSync('cargo', ['build', '-q', '--release', '-p', 'node'], { cwd: repo, stdio: 'inherit' })
  if (built.status !== 0) throw new Error('cargo build -p node failed')
}

/** Cargo's release folder, which CARGO_TARGET_DIR may move; the addon is then named, for this process and its children. */
export const release = path.join(process.env['CARGO_TARGET_DIR'] ?? path.join(repo, 'target'), 'release')
if (process.env['CARGO_TARGET_DIR'] !== undefined) process.env['FERO_ADDON'] ??= path.join(release, 'libfero_node.so')

/** A port free on loopback now. */
export const port = (): Promise<number> => new Promise((ok, no) => {
  const s = net.createServer()
  s.once('error', no)
  s.listen(0, '127.0.0.1', () => {
    const a = s.address()
    s.close(() => { ok(typeof a === 'object' && a !== null ? a.port : 0) })
  })
})

/**
 * A dir of its own inside `scratch`. The store is `objects` beside the dir (spec/HEAL.md 2.3), so
 * each such dir has a store of its own, which goes with the folder: a store another test or an
 * earlier run left would name ids no live server holds, and the open would wait for a holder.
 */
export const ownDir = (scratch: string): string => {
  const dir = path.join(fs.mkdtempSync(path.join(scratch, 'd-')), 'm0')
  fs.mkdirSync(dir)
  return dir
}

/** Waits until `f()` holds, or fails after `ms`. */
export const until = async (what: string, f: () => boolean | Promise<boolean>, ms = 20_000): Promise<void> => {
  const end = Date.now() + ms
  while (!await f()) {
    if (Date.now() > end) throw new Error(`${what}: not within ${ms} ms`)
    await new Promise((ok) => { setTimeout(ok, 5) })
  }
}

/** Ends the server and the client this process runs, whatever they are in the middle of. */
export const endAll = (): void => {
  stopClient()
  if (settingsNow() !== null) stopShell()
}
