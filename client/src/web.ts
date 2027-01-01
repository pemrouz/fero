// The package's entry in a browser, and a page's half of its live client (spec/BROWSER.md 4):
// `fero`, the open, on one client a page, whose links are WebSockets. It is the one file that names
// one, as node.ts is for Node's sockets, and wall 6 holds that nothing it reaches is Node's.
//
// A message is one whole frame, each way. A page that goes away ends its session at once, as a
// program that stops does: what it says last goes out before its sockets close. One the browser
// may bring back keeps its session, until its lease lapses.
import { FeroError, refused } from './error.ts'
import { idBytes, idText } from './id.ts'
import { open, type Opened } from './index.ts'
import { DIAL_MS, type Dialed, type Ends, type Half, liveClient, startClient, stopClient } from './live.ts'
import { later, now } from './world.ts'
import type { ClientOf, OpenOptions } from './types.ts'

/** Dials `address` over a WebSocket. One that names no address throws, and the link is down. */
const dial = (address: string, ends: Ends): Dialed => {
  const s = new WebSocket(`ws://${address}/`, 'fero')
  s.binaryType = 'arraybuffer'
  const late = later(DIAL_MS, () => { s.close() })
  s.onopen = () => { late(); ends.up() }
  s.onmessage = (e: MessageEvent<ArrayBuffer>) => { ends.data(new Uint8Array(e.data)) }
  // A browser says close after an error; Node 22 says the error alone when a dial fails.
  s.onerror = s.onclose = () => { s.onerror = s.onclose = null; late(); ends.down() }
  return {
    write: (bytes) => { if (s.readyState === WebSocket.OPEN) s.send(bytes as Uint8Array<ArrayBuffer>) },
    // What was sent goes first, a session's end among it.
    close: () => { s.close() },
  }
}

/** A page lives as long as its tab. */
const half: Half = { dial, hold: () => () => {} }

let leaves = false
/** Ends the page's session as the page goes, unless the browser may bring it back. */
const endWithPage = (): void => {
  if (leaves || typeof globalThis.addEventListener !== 'function') return
  leaves = true
  globalThis.addEventListener('pagehide', (e) => { if (!(e as PageTransitionEvent).persisted) stopClient() })
}

/** Opens `name` on the page's client, started by its first open for the project it names. */
const openHere = (name: string, opts?: OpenOptions & { readonly project?: string }): Promise<Opened> => {
  if (opts === null || typeof opts !== 'object') return Promise.reject(noProject(name))
  const { project, ...rest } = opts
  if (typeof project !== 'string' || project === '') return Promise.reject(noProject(name))
  const has = liveClient()
  if (has !== null && has.project !== project) {
    return Promise.reject(refused('config', name, { detail: `project ${JSON.stringify(project)}, where this page has ${JSON.stringify(has.project)}`, hint: 'Open every resource of a page in one project.' }))
  }
  return open(name, rest, () => {
    endWithPage()
    return liveClient() ?? startClient(half, project)
  })
}

const noProject = (name: string): FeroError =>
  refused('config', name, { detail: 'no project', hint: `Name the one your server has, as in fero('${name}', { project: 'shop' }): a page has no folder to take it from.` })

/** `fero` in a page: a client's open, `S` the type of the server's handle, `typeof shop`, or of a row; `now` and `id` on it. */
export interface PageFero {
  <S = any>(name: string, opts: OpenOptions & { readonly project: string, rows: 'grouped' }): Promise<ClientOf<S, 'grouped'>>
  <S = any>(name: string, opts: OpenOptions & { readonly project: string, rows: false }): Promise<ClientOf<S, false>>
  <S = any>(name: string, opts: OpenOptions & { readonly project: string, rows?: true }): Promise<ClientOf<S>>
  now(): number
  id(): string
}

/** `fero(name, { project })`, the open, with `now` and `id` on it. */
export const fero = Object.assign(openHere, { now, id: () => idText(idBytes()) }) as unknown as PageFero
export { FeroError }
export { op, type Op } from './op.ts'
export type * from './types.ts'
