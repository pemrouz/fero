// The deriver's restart point (server/derive/DESIGN.md 2.3, 2.4): at each life's start, the
// reader's marks, its home row and the barrier, the claim on its name part, its joined set, and a
// cursor per source slot.
//
// The order is the page's: the marks first, from the local copies of the target's groups (call
// 6's marks form); then the home row, written and seen applied in the local copy of `#groups`
// (the barrier), so every join committed before it is seen; then the claim and the joined set
// `J`. For each source slot `s`, `M(s)` is the lowest mark over `J(s)` and the home slot, a slot
// with no mark reading 0; its cursor `c(s)` says which records are done: the loop reads from
// above it.
//
// A mark is `q × 256 + w`: a marked write `w` of record `q`, or a bare mark, `w` 255. The record a
// mark names runs again at the next start, whatever `w` is (2.4 step 4): its taken writes get kept
// answers or `skipped`, and a write it makes to a slot not yet joined joins it. A bare mark says
// record `q` wrote nothing there, but the record's 256th write to a slot has a bare mark's number,
// and may commit while the same record's join to another slot is still out.
//
// A source slot's done stream (DESIGN 2.4) names a record `d` every write of which, and of every
// record before it, has landed, so the cursor is the higher of the two: a restart passes a record
// whose writes are all in, a log cut past it among them (V5-53).
import { rule } from '../../client/src/rule.ts'
import { type Client } from '../../client/src/client.ts'
import { type Resource } from '../../client/src/opens.ts'
import { type Ack, type Handle } from '../../client/src/handle.ts'
import { FeroError, refused } from '../../client/src/error.ts'
import { type Parts, versionText, readVersionText } from '../../client/src/codec/version.ts'
import { SLOTS, slotOfText } from '../../client/src/codec/slot.ts'
import { atOrPast } from '../../client/src/positions.ts'
import { DONE_PART, hid, partitionOf, sid } from './issue.ts'

/** One of a reader's streams at one output slot, as call 6's marks form gives it: its applied mark. */
export interface MarkAt { readonly slot: number, readonly stream: bigint, readonly mark: bigint }

/** A row of `#groups` as the local copy holds it. */
export interface GroupRow { readonly version: Parts, readonly value: unknown }

/**
 * What a life reads from its own server (6.2 pick 2): call 6's reads, as values until their bytes
 * are drawn. Rows are as the last take left them; marks are as they stand at the call.
 */
export interface Local {
  /** Form 5 on the target: each stream of the name part `h`, at each output slot, with its applied mark. */
  marks(h: bigint): Iterable<MarkAt>
  /** Form 1 on `#groups`: the row `[partition, row]`, or null for none. */
  row(partition: string, row: string): GroupRow | null
  /** Form 3 on `#groups`: one partition's rows, by their second step, every page of the pass read with no take between. */
  rows(partition: string): Iterable<readonly [string, unknown]>
  /** Resolves after the next take, when the rows may have moved; rejects once the life stops, which ends the start. */
  taken(): Promise<void>
  /**
   * A fresh point of the target (call 9; the server page's 2.13): true once this server's copies
   * have applied what each of its groups had committed at the call, false if not reached.
   */
  point(): Promise<boolean>
}

/** What a life's start gives the loop. */
export interface Restart {
  /** The home slot `o_h`, joined for every source slot; null only with `joined-slots.2` switched off. */
  readonly home: number | null
  /** The joined set `J`, as (source slot, output slot) pairs. */
  readonly joined: readonly (readonly [number, number])[]
  /** Per source slot, its lowest mark `M(s)`; a source slot with no entry reads 0. */
  readonly lowest: ReadonlyMap<number, bigint>
  /** Per source slot, the record its done stream names; a source slot with no entry reads 0. */
  readonly done: ReadonlyMap<number, bigint>
  /** Per source slot, its cursor `c(s)`: records at or below it are done. A slot with no entry reads 0. */
  readonly cursors: ReadonlyMap<number, bigint>
}

/** What a life's start is given. */
export interface RestartOpts {
  client: Client
  /** `#groups`, as the client's step object holds it. */
  groups: Resource
  /** The target's name, which names the partition. */
  target: string
  /** The reader name. */
  name: string
  /** The name's name part (2.2). */
  h: bigint
  local: Local
  /** Asked before each write: it throws once the deriver is stopped, which writes nothing after (2.1). */
  going?: () => void
}

/** The home slot of a reader name: the slot of its text (2.3; `joined-slots.2`). */
export const homeSlot = (name: string): number => slotOfText(name)

/** The home row's key in the partition. */
export const homeRow = (name: string): string => `home:${name}`

/** The claim row's key in the partition: one name per name part (2.3). */
export const claimRow = (h: bigint): string => `claim:${h.toString(16)}`

/** The version a row never written has, which a guard on it passes only for such a row. */
const NEVER = versionText(0, 0)

/**
 * A mark's cursor (2.4 step 4; `derive-loop.1`): records at or below it are done. The record the
 * mark names, `r`, runs again, whatever its `w`.
 */
export const cursorOf = (m: bigint): bigint => {
  if (m === 0n) return 0n
  const r = m >> 8n
  // Off, a record is done at any w: the cursor passes the record the mark names.
  if (rule('derive-loop.1', () => false, true)) return r
  // No real mark is below 256: sequences start at 1.
  return r === 0n ? 0n : r - 1n
}

/**
 * The lowest mark of each source slot over its joined slots and home (2.4 step 3;
 * `srchi-marks.11`), a slot with no mark reading 0. A source slot with no stream and no join has
 * no entry.
 */
export const lowest = (h: bigint, marks: Iterable<MarkAt>, joined: Iterable<readonly [number, number]>, home: number | null): Map<number, bigint> => {
  // Per source slot, per output slot, its mark.
  const at = new Map<number, Map<number, bigint>>()
  for (const m of marks) {
    const s = Number(m.stream & 0xfffn)
    if (m.stream !== sid(h, s)) throw new Error(`fero: a mark of stream ${m.stream.toString(16)}, not one of name part ${h.toString(16)}`)
    if (!(Number.isInteger(m.slot) && m.slot >= 0 && m.slot < SLOTS)) throw new Error(`fero: a mark at slot ${m.slot}`)
    let outs = at.get(s)
    if (outs === undefined) {
      outs = new Map()
      at.set(s, outs)
    }
    // Two marks for one stream at one slot count as the lower (6.2 pick 6).
    const had = outs.get(m.slot)
    if (had === undefined || m.mark < had) outs.set(m.slot, m.mark)
  }
  // Per source slot, its joined slots and home.
  const slots = new Map<number, Set<number>>()
  const of = (s: number): Set<number> => {
    let set = slots.get(s)
    if (set === undefined) {
      set = new Set(home === null ? [] : [home])
      slots.set(s, set)
    }
    return set
  }
  for (const s of at.keys()) of(s)
  for (const [s, o] of joined) of(s).add(o)
  const out = new Map<number, bigint>()
  for (const [s, set] of slots) {
    const outs = at.get(s)
    let low: bigint | null = null
    for (const o of set) {
      const m = outs?.get(o)
      // Off, a slot that holds no mark is passed over, so the lowest is over marked slots only.
      const v = m ?? rule('srchi-marks.11', () => 0n, null)
      if (v !== null && (low === null || v < low)) low = v
    }
    out.set(s, low ?? 0n)
  }
  return out
}

/**
 * The record each source slot's done stream names: its mark at the home slot, a bare mark's
 * number. A mark of another stream, at another slot or with another `w` is a fault: no deriver of
 * this name makes one. With no home slot (`joined-slots.2` switched off) none is read.
 */
export const doneOf = (h: bigint, marks: Iterable<MarkAt>, home: number | null): Map<number, bigint> => {
  const out = new Map<number, bigint>()
  if (home === null) return out
  for (const m of marks) {
    const s = Number(m.stream & 0xfffn)
    if (m.stream !== hid(h, s)) throw new Error(`fero: a mark of stream ${m.stream.toString(16)}, not a done stream of name part ${h.toString(16)}`)
    if (m.slot !== home || (m.mark & 255n) !== 255n) throw new Error(`fero: a done mark ${m.mark} at slot ${m.slot}, not a bare mark at the home slot ${home}`)
    const d = m.mark >> 8n
    if (d > (out.get(s) ?? 0n)) out.set(s, d)
  }
  return out
}

/** A `j:{s}:{o}` row's two slots; null for a row of another kind (6.2 pick 5). */
export const joinOf = (row: string): readonly [number, number] | null => {
  if (!row.startsWith('j:')) return null
  const m = /^j:(0|[1-9][0-9]{0,3}):(0|[1-9][0-9]{0,3})$/.exec(row)
  const s = Number(m?.[1])
  const o = Number(m?.[2])
  if (m === null || s >= SLOTS || o >= SLOTS) throw new Error(`fero: a joined-slot row ${JSON.stringify(row)} that does not read`)
  return [s, o]
}

/** A write's answer, or the error it ended with. */
const answered = async (h: unknown): Promise<Ack> => {
  if (h instanceof FeroError) throw h
  return await (h as Handle<Ack>)
}

/**
 * A life's start (2.1 steps 1 to 4): the marks, then the home row and the barrier, the claim and
 * the joined set, then each source slot's lowest mark and cursor. Rejects with the home write's
 * error, or `config` when another name holds the name part.
 */
export const restart = async (o: RestartOpts): Promise<Restart> => {
  const { client, groups, target, name, h, local } = o
  const partition = partitionOf(target, h)
  const put = (row: string, value: unknown, opts?: unknown): Promise<Ack> => {
    o.going?.()
    return answered(client.write(groups, [partition, row], 'update', value, opts))
  }
  // Off, the life has no home slot: no home row, no barrier, and no home in the lowest or in the
  // issuer's bare marks (joined-slots.2; 6.2 pick 3).
  const home = rule('joined-slots.2', () => homeSlot(name), null)
  // 1. The marks, first: each rests on joins committed before the home row below; and the done
  // marks, which rest on nothing the start reads after them.
  const marks = [...local.marks(h)]
  const dones = [...local.marks(h | DONE_PART)]
  // 2. Home and the barrier.
  const barrier = async (): Promise<void> => {
    if (home === null) return
    let ack = await put(homeRow(name), { slot: home })
    // A done that was skipped gives no version to wait for: the row is written again (6.2 pick 3).
    while (ack.version === undefined) ack = await put(homeRow(name), { slot: home })
    const want = readVersionText(ack.version)
    for (;;) {
      const seen = local.row(partition, homeRow(name))
      if (seen !== null && atOrPast(seen.version, want)) return
      await local.taken()
    }
  }
  await barrier()
  // 3. The claim on the name part: the first name keeps it.
  for (;;) {
    const claim = local.row(partition, claimRow(h))
    if (claim !== null) {
      const holder = (claim.value as { name?: unknown } | null)?.name
      if (holder === name) break
      throw refused('config', target, {
        detail: `the deriver ${JSON.stringify(name)} shares its name part ${h.toString(16)} with ${JSON.stringify(holder)}, which holds it`,
        hint: `Give the deriver ${JSON.stringify(name)} another name: ${JSON.stringify(holder)} already derives into ${target} under the same name part.`,
      })
    }
    let won = false
    try {
      // A done that was skipped is no win: another copy's answer is gone, and it may have been a conflict.
      won = (await put(claimRow(h), { name }, { if: { version: NEVER } })).version !== undefined
    } catch (e) {
      if (!(e instanceof FeroError)) throw e
    }
    if (won) break
    // Another life won the race, or the answer is not known: see what the copy holds after a
    // barrier, or, with no home slot, after the next take.
    if (home === null) await local.taken()
    else await barrier()
  }
  // The joined set, after the barrier: every join committed before the home row.
  const joined: (readonly [number, number])[] = []
  for (const [row] of local.rows(partition)) {
    const pair = joinOf(row)
    if (pair !== null) joined.push(pair)
  }
  // 4. The lowest, and the cursors: each the higher of the lowest mark's and the done mark's.
  const low = lowest(h, marks, joined, home)
  // Off, the done marks are not read: a record whose writes all landed runs again.
  const done = rule('derive-loop.7', () => doneOf(h, dones, home), new Map<number, bigint>())
  const cursors = new Map<number, bigint>()
  for (const [s, m] of low) cursors.set(s, cursorOf(m))
  for (const [s, d] of done) if (d > (cursors.get(s) ?? 0n)) cursors.set(s, d)
  return { home, joined, lowest: low, done, cursors }
}
