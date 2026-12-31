// Node's half of a live client process: a socket, a child process, and a hold on the process
// (spec/SHELL.md 2.12). None of them is a clock, random source or timer, but a test world must
// not meet them, and a browser must not load them: this is the one file that names `node:net`
// and `node:child_process`, and it is reached only from `live.ts` (the client's live links) and
// `server/spawn.ts` (`fero.spawn`), never from `index.ts`'s cone. The walls hold that (wall 6),
// and the clock lint lets this file name those two modules and no other (tools/clock-lint.mjs).
// Under a world each call throws, by `onlyLive`.
import net from 'node:net'
import { spawn, type ChildProcess } from 'node:child_process'
import { later, onlyLive } from './world.ts'

/** What a link's owner gives `dial`: the link is up, bytes came, the link is down (once). */
export interface Ends {
  up(): void
  data(bytes: Uint8Array): void
  down(): void
}

/** A link `dial` made: bytes go out on it, and `close` ends it. */
export interface Dialed {
  write(bytes: Uint8Array): void
  close(): void
}

/**
 * How long a dial may take, in ms: a host that is off or behind a wall answers nothing, and the
 * system would wait for minutes, before the next address is tried and while the process ends.
 */
export const DIAL_MS = 5000

/**
 * Dials `address` (`host:port`, a host in brackets for IPv6) over TCP with Nagle's wait off, a
 * client's live link. `ends.down` is called once, when the link ends for any reason, a failed
 * dial and `close` included. The socket never keeps the process: only `hold` does. Under a world it throws: the runner links each process, and a
 * browser's link is a later slice's.
 */
export const dial = (address: string, ends: Ends): Dialed => {
  onlyLive('no socket is dialed under a world; its runner links each process')
  const at = address.lastIndexOf(':')
  const host = address.slice(0, at).replace(/^\[(.*)\]$/, '$1')
  const s = net.createConnection({ host, port: Number(address.slice(at + 1)), noDelay: true })
  s.unref()
  const late = later(DIAL_MS, () => { s.destroy() })
  s.on('connect', () => { late(); ends.up() })
  s.on('data', (b: Uint8Array) => ends.data(b))
  // An error is followed by 'close', which says the link is down.
  s.on('error', () => {})
  s.on('close', () => { late(); ends.down() })
  return {
    write: (bytes) => { if (!s.destroyed) s.write(bytes) },
    // What was written goes first, a session's end among it; a dial not up yet has nothing.
    close: () => { if (s.connecting) s.destroy(); else s.destroySoon() },
  }
}

/** A child process `child` started. */
export type Child = ChildProcess

/**
 * Starts `file` with `args` in a child process of this Node.js, its standard input as `stdin`
 * says, its output piped, and its variables `env`, this process's when undefined (`fero.spawn`,
 * `spawn.1`). Under a world it throws.
 */
export const child = (file: string, args: readonly string[], stdin: 'pipe' | 'ignore', env?: Readonly<Record<string, string | undefined>>): Child => {
  onlyLive('no child process is started under a world')
  return spawn(globalThis.process.execPath, [file, ...args], { stdio: [stdin, 'pipe', 'pipe'], env: env as NodeJS.ProcessEnv | undefined })
}

/**
 * Keeps this Node process alive until let go: a message port with a listener and no message, a
 * handle that keeps Node's loop alive and does nothing else (no clock, no timer, no socket). It
 * gives back what lets it go; letting go twice does nothing. The live client holds while app
 * code waits on it (spec/SHELL.md 2.12). Under a world it throws.
 */
export const hold = (): (() => void) => {
  onlyLive('no process is held under a world')
  const { port1 } = new MessageChannel()
  port1.onmessage = () => {}
  return () => { port1.close() }
}
