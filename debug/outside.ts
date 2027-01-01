// What a call run again may not do (debug/DESIGN.md 2.4, 5 bar 5): reach outside its process. Its
// handler may charge a card or send a mail. Node itself stops a write to a file and the start of a
// program (`again.ts` runs the process so); what would leave by the network is stopped here, before
// a name is looked up, and each is told with where it went.
import childProcess from 'node:child_process'
import dgram from 'node:dgram'
import dns from 'node:dns'
import { syncBuiltinESMExports } from 'node:module'
import net from 'node:net'

/** Thrown where code reaches out. */
export class Outside extends Error {
  override readonly name = 'Outside'
  constructor(to: string) { super(`a call run again reaches nothing outside: ${to}`) }
}

/** Whether `e` is only that this process kept code from the outside, which a live server would not have. */
export const isStopped = (e: unknown): boolean =>
  e instanceof Outside || e instanceof Error && ((e as { code?: unknown }).code === 'ERR_ACCESS_DENIED' || isStopped(e.cause))

type Fns = Record<string, unknown>

/** Where a socket's connect goes, by its arguments: a port and a host, a path, or an object of them, which Node may hand on in a list. */
const placeOf = (args: readonly unknown[]): string => {
  const [a, b] = Array.isArray(args[0]) ? args[0] as unknown[] : args
  if (a !== null && typeof a === 'object') {
    const { path, host, port } = a as { path?: string, host?: string, port?: number }
    return path ?? `${host ?? 'localhost'}:${port}`
  }
  return typeof a === 'string' && Number.isNaN(Number(a)) ? a : `${typeof b === 'string' ? b : 'localhost'}:${String(a)}`
}

/** From here on this process connects to nothing, and each try of it is given to `tried` and throws, or ends the socket. */
export const shut = (tried: (to: string) => void): void => {
  const stop = (to: string): Outside => {
    tried(to)
    return new Outside(to)
  }
  const put = (on: object, name: string, by: (this: never, ...args: unknown[]) => unknown): void => { (on as Fns)[name] = by }
  // Every connection of Node's is one of these: http's, fetch's and a TLS one too.
  put(net.Socket.prototype, 'connect', function (this: net.Socket, ...args) {
    const e = stop(`connects to ${placeOf(args)}`)
    process.nextTick(() => this.destroy(e))
    return this
  })
  // A server of the app's own opens no port, and is not told: it may run beside the one that does.
  put(net.Server.prototype, 'listen', function (this: net.Server) { return this })
  for (const name of ['send', 'connect', 'bind']) {
    put(dgram.Socket.prototype, name, (...args) => { throw stop(`sends a packet${name === 'send' ? ` to ${args.slice(1).filter((x) => typeof x === 'string' || typeof x === 'number').reverse().join(':')}` : ''}`) })
  }
  for (const on of [dns, dns.promises, dns.Resolver.prototype, dns.promises.Resolver.prototype] as object[]) {
    for (const name of Object.getOwnPropertyNames(on)) {
      if (/^(lookup|resolve|reverse)/.test(name)) put(on, name, (...args) => { throw stop(`looks up ${String(args[0])}`) })
    }
  }
  put(process, 'kill', (pid) => { throw stop(`signals process ${String(pid)}`) })
  for (const name of ['spawn', 'spawnSync', 'exec', 'execSync', 'execFile', 'execFileSync', 'fork']) {
    put(childProcess, name, (...args) => { throw stop(`starts ${String(args[0])}`) })
  }
  syncBuiltinESMExports()
}
