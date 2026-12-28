// Where a life of the deriver starts (server/derive/DESIGN.md 2.4): a cursor for each source
// slot, from the reader's done marks alone.
//
// A source slot's done stream holds bare marks at the name's home slot. The one it stands at
// names a record: every write of it, and of every record before it, has committed. So a life
// reads the source from the record after it. What the life runs again past it is answered as
// repeats, by the numbers each write carries.
//
// The marks are read from this server's own copies, which may lag. A mark only rises, so a copy
// behind gives a lower record and more is run again, never less. Only a stop for good needs a
// fresh point first (2.7).
import { rule } from '../../client/src/rule.ts'
import { refused } from '../../client/src/error.ts'
import { SLOTS } from '../../client/src/codec/slot.ts'
import { DONE_PART, hid, homeSlot } from './issue.ts'

/** One of a reader's streams at one output slot, as call 6's marks form gives it: its applied mark. */
export interface MarkAt { readonly slot: number, readonly stream: bigint, readonly mark: bigint }

/** What a life reads from its own server. */
export interface Local {
  /** Call 6's form 5 on the target: each stream of the name part `h`, at each output slot, with its applied mark, as they stand at the call. */
  marks(h: bigint): Iterable<MarkAt>
  /**
   * A fresh point of the target (call 9; the server page's 2.13): true once this server's copies
   * have applied what each of its groups had committed at the call, false if not reached.
   */
  point(): Promise<boolean>
}

/** Per source slot, its cursor: records at or below it are done. A slot with no entry reads 0. */
export type Cursors = ReadonlyMap<number, bigint>

/**
 * Where a life of the deriver `name` into `target` starts, `h` its name part. Throws `config`
 * when the name part's done marks are at another name's home slot, and a fault for a mark no
 * deriver makes.
 */
export const restart = (target: string, name: string, h: bigint, local: Local): Cursors => {
  const home = homeSlot(name)
  const out = new Map<number, bigint>()
  for (const m of local.marks(h | DONE_PART)) {
    const s = Number(m.stream & BigInt(SLOTS - 1))
    if (m.stream !== hid(h, s)) throw new Error(`fero: a mark of stream ${m.stream.toString(16)}, not a done stream of name part ${h.toString(16)}`)
    if ((m.mark & 255n) !== 255n) throw new Error(`fero: a done mark ${m.mark}, not a bare mark's number`)
    if (m.slot !== home) {
      throw refused('config', target, {
        detail: `the deriver ${JSON.stringify(name)} shares its name part ${h.toString(16)} with another name, whose marks ${target} holds`,
        hint: `Give the deriver ${JSON.stringify(name)} another name: a deriver under the same name part already writes ${target}.`,
      })
    }
    // Off, a cursor passes one record more than its mark names (`derive-loop.1`).
    const d = (m.mark >> 8n) + rule('derive-loop.1', () => 0n, 1n)
    // Two marks of one stream are both true, so the higher counts.
    if (d > (out.get(s) ?? 0n)) out.set(s, d)
  }
  return out
}
