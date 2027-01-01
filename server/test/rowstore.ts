// A small row store for tests on a scripted line: it answers call 6 and makes each take's kind 7 and
// kind 8 items as SHAPES 10.1, 10.3 and 10.6 draw them, as the kernel does for one resource.
import { AGAIN, NOTICES } from '../items.ts'
import type { ReadQuery } from '../line.ts'
import { ID, take } from './stub.ts'
import { Reader, Writer } from '../../client/src/codec/num.ts'
import { type Step, putSteps, readSteps } from '../../client/src/codec/change.ts'
import { putPosition } from '../../client/src/codec/version.ts'
import { putValue } from '../../client/src/codec/value.ts'
import { slotOfText } from '../../client/src/codec/slot.ts'

/** A remove, in a take's changes. */
export const OUT = Symbol('remove')

export interface Place { readonly key: readonly Step[], readonly group: number, there: boolean, value: unknown, seq: number }

/** A change of a take: a row's key, one step as its text alone, and its value, or `OUT`. */
export type Change = readonly [key: string | readonly Step[], v: unknown]

/** How a take is told: kind 7 listened or lean, one notice a row; kind 7 listened a notice a change, as before 5.15; or kind 8. */
export type How = 'listened' | 'lean' | 'records' | 'again'

/**
 * A row store as the kernel keeps one resource's: places numbered per group (group 1's from
 * 1,024, as a region's own chunk), each with its key for good; reads as of the last take, which
 * here is the state, since a take applies its changes.
 */
export class Rows {
  readonly places = new Map<number, Place>()
  readonly #byKey = new Map<string, number>()
  readonly #next: number[]
  #seq = 0
  /** Each group's first place number: group 1's from 1,024 unless a row names another. */
  constructor(next: readonly [number, number] = [0, 1024]) {
    this.#next = [...next]
  }
  /** Rows per pass call: a pass goes on from its cursor. */
  perPass = 2

  #place(key: readonly Step[]): number {
    const k = JSON.stringify(key)
    const had = this.#byKey.get(k)
    if (had !== undefined) return had
    const group = typeof key[0] === 'string' && slotOfText(key[0]) >= 2048 ? 1 : 0
    const n = this.#next[group] as number
    this.#next[group] = n + 1
    this.places.set(n, { key, group, there: false, value: undefined, seq: 0 })
    this.#byKey.set(k, n)
    return n
  }

  /** Puts a row with no take: as if it were there before the backing's first read. */
  put(key: string | readonly Step[], v: unknown): number {
    const n = this.#place(typeof key === 'string' ? [key] : key)
    const p = this.places.get(n) as Place
    p.there = true
    p.value = v
    p.seq = ++this.#seq
    return n
  }

  #row(w: Writer, p: Place): void {
    putPosition(w, 0, p.seq)
    putValue(w, p.value)
  }

  /** Call 6's answer, in SHAPES 10.1's bytes. */
  answer(q: ReadQuery): Uint8Array {
    const w = new Writer(256)
    switch (q.form) {
      case 'count': w.varint([...this.places.values()].filter((p) => p.there).length); break
      case 'key':
        for (const k of q.keys) {
          const n = this.#byKey.get(JSON.stringify(readSteps(new Reader(k))))
          const p = n === undefined ? undefined : this.places.get(n)
          if (n === undefined || p === undefined || !p.there) { w.u8(0); continue }
          w.u8(1)
          w.varint(n)
          this.#row(w, p)
        }
        break
      case 'number':
        for (const n of q.numbers) {
          const p = this.places.get(n)
          if (p === undefined) { w.varint(0); continue }
          putSteps(w, p.key)
          if (!p.there) { w.u8(0); continue }
          w.u8(1)
          this.#row(w, p)
        }
        break
      case 'pass': {
        const part = q.partition === null ? null : JSON.stringify(readSteps(new Reader(q.partition)))
        const order = [...this.places].filter(([, p]) => part === null || part === JSON.stringify(p.key.slice(0, 1))).map(([n]) => n).sort((a, b) => a - b)
        const from = order.findIndex((n) => n >= q.cursor)
        let gave = 0
        let k = from < 0 ? order.length : from
        for (; k < order.length && gave < this.perPass; k++) {
          const n = order[k] as number
          const p = this.places.get(n) as Place
          if (!p.there) continue
          w.u8(1)
          putSteps(w, p.key)
          w.varint(n)
          this.#row(w, p)
          gave++
        }
        w.u8(0)
        w.varint(k < order.length ? order[k] as number : 0)
        break
      }
      case 'marks': throw new Error('no marks here')
    }
    return w.copy()
  }

  /**
   * One take: applies each change in order and gives its items, as the kernel gives them: per
   * group, kind 8 (`again`) with each row named once in number order and its row as the last
   * take left it, or kind 7, listened (fields 4 and 5) or lean, one notice a row (spec/SURFACE.md
   * 5.15): in the order of each row's first change, with its last change's version and type, bit
   * 3 only if every change left the row as it was, bit 5 for a row there before and not now, and
   * none for a row neither there before nor now; while listened, bit 2, the row now (unless bit 3
   * or 5) and the row before on each. `records` is a listened take told a notice a change, as the
   * kernel did before 5.15, which `data` folds the same.
   */
  take(changes: readonly Change[], how: How): Uint8Array {
    return take(...this.items(changes, how))
  }

  /** One take's items, as `take` gives them. */
  items(changes: readonly Change[], how: How): [number, Uint8Array][] {
    const before = new Map<number, { there: boolean, value: unknown, seq: number }>()
    /** Each row's notice so far, in the order of its first change: its last type, and whether every change left it as it was. */
    const told = new Map<number, { out: boolean, same: boolean }>()
    const notices: Writer[] = [new Writer(64), new Writer(64)]
    for (const [key, v] of changes) {
      const n = this.#place(typeof key === 'string' ? [key] : key)
      const p = this.places.get(n) as Place
      const first = !before.has(n)
      if (first) before.set(n, { there: p.there, value: p.value, seq: p.seq })
      if (v === OUT && !p.there) continue
      const was = { there: p.there, value: p.value }
      const out = v === OUT
      const same = !out && p.there && Object.is(p.value, v)
      p.there = !out
      p.value = out ? undefined : v
      p.seq = ++this.#seq
      const had = told.get(n)
      told.set(n, { out, same: (had?.same ?? true) && same })
      if (how !== 'records') continue
      const w = notices[p.group] as Writer
      w.u8((out ? 2 : 0) | (first ? 4 : 0) | (same ? 8 : 0) | (out ? 32 : 0))
      w.varint(n)
      putPosition(w, 0, p.seq)
      if (!same && !out) putValue(w, p.value)
      if (first) {
        if (was.there) putValue(w, was.value)
        else w.u8(0)
      }
    }
    if (how === 'listened' || how === 'lean') {
      for (const [n, { out, same }] of told) {
        const p = this.places.get(n) as Place
        const b = before.get(n) as { there: boolean, value: unknown, seq: number }
        if (!b.there && !p.there) continue
        const listened = how === 'listened'
        const w = notices[p.group] as Writer
        w.u8((out ? 2 : 0) | (listened ? 4 : 0) | (same ? 8 : 0) | (b.there && !p.there ? 32 : 0))
        w.varint(n)
        putPosition(w, 0, p.seq)
        if (!listened) continue
        if (!same && p.there) putValue(w, p.value)
        if (b.there) putValue(w, b.value)
        else w.u8(0)
      }
    }
    const items: [number, Uint8Array][] = []
    for (const g of [0, 1]) {
      const body = new Writer(64)
      body.raw(ID)
      body.u16(g)
      if (how === 'again') {
        const rows = [...before.keys()].filter((n) => (this.places.get(n) as Place).group === g).sort((a, b) => a - b)
        if (rows.length === 0) continue
        for (const n of rows) {
          const b = before.get(n) as { there: boolean, value: unknown, seq: number }
          body.varint(n)
          if (!b.there) { body.u8(0); continue }
          body.u8(1)
          putPosition(body, 0, b.seq)
          putValue(body, b.value)
        }
        items.push([AGAIN, body.copy()])
      } else {
        const w = notices[g] as Writer
        if (w.n === 0) continue
        body.raw(w.bytes())
        items.push([NOTICES, body.copy()])
      }
    }
    return items
  }
}
