// What a method call run again alone stands on (debug/DESIGN.md 2.4): a client on the line, which
// draws no bytes of its own, so that a call comes out the same each time.
import type { Client } from '../client/src/client.ts'
import { install, uninstall } from '../client/src/world.ts'
import type { MakeClient } from '../server/main.ts'
import type { Host } from './play.ts'

/** What a call's client draws its session's id from, never the run stream's. */
const SESSION_BYTE = 0x11
/** A write's resend span is 1,000 ms and the drawn 2 bytes mod 1,001 (client/src/client.ts). */
const SPAN_BASE = 1000

/** Runs `make` with the seeded bytes drawn from `fill`: a call's client draws its session id and its resend span there. */
export type Draws = <T>(fill: (into: Uint8Array) => void, make: () => T) => T

/** A call's client, made by `make` in a world whose bytes `draws` gives. */
export const clientOf = (draws: Draws, make: MakeClient): Host['client'] => (now, wake, span) =>
  draws((into) => {
    const past = (span ?? SPAN_BASE) - SPAN_BASE
    into.set(into.length === 2 ? [past & 0xff, past >> 8] : into.fill(SESSION_BYTE))
  }, () => make({ line: true, wake, fault: (_l, e) => { throw e }, clock: now, print: () => {} }))

/** Runs `play` in a world of its own, which gives a call's client its bytes and no other any, and takes it away again. The client is loaded here: the big world's run with Rust clients loads none. */
export const alone = async <T>(play: (client: Host['client']) => Promise<T>): Promise<T> => {
  let bytes: ((into: Uint8Array) => void) | null = null
  install({
    now: () => 0,
    fill: (into) => {
      if (bytes === null) throw new Error('seeded bytes drawn outside a call\'s client')
      bytes(into)
    },
    binds: () => true,
  })
  const draws: Draws = (fill, make) => {
    bytes = fill
    try {
      return make()
    } finally {
      bytes = null
    }
  }
  try {
    const { Client: Made } = await import('../client/src/client.ts')
    return await play(clientOf(draws, (o): Client => new Made({ ...o, project: '' })))
  } finally {
    uninstall()
  }
}
