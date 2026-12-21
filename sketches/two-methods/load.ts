// The callers of each app, and the check of what they were told against what is stored (FRAME.md,
// "What is measured", item 1). A `Load` makes one caller's next calls; `check` gives the broken
// rules it found.
import { performance } from 'node:perf_hooks'
import { FeroError, op } from '../../server/index.ts'
import { freshId } from './apps.ts'

export type Said = 'ok' | 'refused' | 'busy' | 'unknown'
export interface Load {
  /** Makes partition `p`. */
  init(p: string): Promise<void>
  /** One caller's one turn on `p`: `call` makes, times and counts each call. */
  turn(p: string, call: Call): Promise<void>
  /** Other code's plain write to `p`. */
  other(p: string, k: number): Promise<unknown>
  /** The rules broken in `p`. */
  check(p: string): Promise<string[]>
}
/** Makes a call; gives what it said and its value. */
export type Call = (f: () => PromiseLike<any>) => Promise<{ said: Said, value: any }>

/** What a caller was told that is no answer of the app's own, and how often. */
export const why = new Map<string, number>()
const note = (what: string): Said => { why.set(what, (why.get(what) ?? 0) + 1); return 'busy' }
const app = (reason: unknown): Said => (['sold out', 'taken', 'not yours'].includes(String(reason)) || String(reason).startsWith('bad line') ? 'refused' : note(`threw: ${String(reason)}`))
/** What an error says: the app's own refusal, a give-up, or that nobody knows. */
export const saidOf = (e: unknown): Said => {
  if (!(e instanceof FeroError)) throw e
  if (e.code === 'threw') return app(e.reason)
  if (e.code === 'conflict') return note('conflict')
  if (e.outcome === 'unknown' || e.code === 'timeout') return 'unknown'
  if (e.code === 'no-leader' || e.code === 'retry') return 'unknown'
  return note(e.code)
}
const rand = (n: number): number => Math.floor(Math.random() * n)
const get = async (f: () => PromiseLike<any>): Promise<any> => {
  for (let i = 0; ; i++) {
    try { return await f() } catch (e) { if (i > 20) throw e; await new Promise((ok) => { setTimeout(ok, 200) }) }
  }
}

/** Two holds of one thing that were both held for sure at one moment. */
interface Held { readonly from: number, readonly to: number, readonly what: string }
const twice = (list: Held[], meet: (a: any, b: any) => boolean): number => {
  const l = [...list].sort((a, b) => a.from - b.from)
  let n = 0
  const live: Held[] = []
  for (const h of l) {
    for (let i = live.length - 1; i >= 0; i--) {
      const x = live[i] as Held
      if (x.to <= h.from) live.splice(i, 1)
      else if (meet(x, h)) n++
    }
    live.push(h)
  }
  return n
}

const START = 200
const stock = (data: any, slow: boolean): Load => {
  const s = new Map<string, { ok: number, maybe: number, add: number, addMaybe: number, lefts: number[] }>()
  const of = (p: string) => { let x = s.get(p); if (x === undefined) s.set(p, x = { ok: 0, maybe: 0, add: 0, addMaybe: 0, lefts: [] }); return x }
  return {
    init: async (p) => { of(p); await get(() => data[p].put(slow ? { stock: 1e6, earned: 0 } : { stock: START, seen: 0 })) },
    turn: async (p, call) => {
      const n = 1 + rand(3)
      const r = await call(() => (slow ? data.buy({ item: p, n }) : data[p].take(n)))
      const x = of(p)
      if (r.said === 'ok') { x.ok += n; if (r.value < 0) x.lefts.push(r.value) }
      if (r.said === 'unknown') x.maybe += n
      if (r.said === 'refused' && !slow) {
        const a = await call(() => data[p].add(START))
        if (a.said === 'ok') x.add += START
        if (a.said === 'unknown') x.addMaybe += START
      }
    },
    // A feed that restocks, one at a time, by plain writes.
    other: (p) => data[p].stock.set(op.incr(1)).then(() => { of(p).add++ }, (e: unknown) => { if (saidOf(e) === 'unknown') of(p).addMaybe++ }),
    check: async (p) => {
      const x = of(p), row = await get(() => data[p].audit()), out: string[] = []
      const start = slow ? 1e6 : START
      if (slow && x.add + x.addMaybe === 0 && row.earned !== (start - row.stock) * (100 + p.length)) out.push(`${p}: ${row.earned} earned for ${start - row.stock} sold`)
      if (row.stock < 0 || x.lefts.length > 0) out.push(`${p}: stock below zero`)
      const most = start + x.add + x.addMaybe - x.ok, least = start + x.add - x.ok - x.maybe
      if (row.stock > most || row.stock < least) out.push(`${p}: ${row.stock} left, not ${least} to ${most}: ${row.stock > most ? 'oversold' : 'lost'} ${row.stock > most ? row.stock - most : least - row.stock}`)
      return out
    },
  }
}

const claim = (data: any): Load => {
  const s = new Map<string, { claims: number[], maybe: number, seen: number }>()
  const of = (p: string) => { let x = s.get(p); if (x === undefined) s.set(p, x = { claims: [], maybe: 0, seen: 0 }); return x }
  return {
    init: async (p) => { of(p); await get(() => data[p].put({ owner: null, claims: 0, seen: 0 })) },
    turn: async (p, call) => {
      const who = freshId(), x = of(p)
      const r = await call(() => data[p].claim(who))
      if (r.said === 'refused' || r.said === 'busy') return
      if (r.said === 'unknown') x.maybe++
      if (r.said === 'ok') x.claims.push(r.value)
      // A release nobody answered for is asked again: a second one says `not yours`.
      for (let i = 0; i < 60; i++) {
        const e = await call(() => data[p].release(who))
        if (e.said === 'ok' || e.said === 'refused') return
        await new Promise((ok) => { setTimeout(ok, 50) })
      }
    },
    other: (p, k) => data[p].seen.set(k + 1).then(() => { of(p).seen = Math.max(of(p).seen, k + 1) }),
    check: async (p) => {
      const x = of(p), row = await get(() => data[p].audit()), out: string[] = []
      if (row.seen < x.seen) out.push(`${p}: another writer's ${x.seen} was put back to ${row.seen}`)
      const dup = x.claims.length - new Set(x.claims).size
      if (dup > 0) out.push(`${p}: ${dup} claims with a number already given`)
      if (row.claims < x.claims.length || row.claims > x.claims.length + x.maybe) out.push(`${p}: counts ${row.claims} claims, not ${x.claims.length} to ${x.claims.length + x.maybe}`)
      return out
    },
  }
}

const HOURS = 400
interface Slot { room: string, id: string, from: number, to: number }
const rooms = (data: any, fill: number): Load => {
  const s = new Map<string, { slot: Slot, held: Held, gone: 'no' | 'yes' | 'maybe', sure: boolean }[]>()
  const of = (p: string) => { let x = s.get(p); if (x === undefined) s.set(p, x = []); return x }
  return {
    init: async (p) => {
      of(p)
      // Rows that are not in anyone's way: far past the hours the callers book.
      for (let i = 0; i < fill; i += 1000) await get(() => data[p].fill(Array.from({ length: Math.min(1000, fill - i) }, (_, k) => [`bf${i + k}`, { from: 1e6 + (i + k) * 2, to: 1e6 + (i + k) * 2 + 1 }])))
      if (fill === 0) await get(() => data[p].fill([['note', 0]]))
    },
    turn: async (p, call) => {
      const from = rand(HOURS), slot = { room: p, id: `b${freshId()}`, from, to: from + 1 + rand(20) }
      const r = await call(() => data[p].book(slot))
      if (r.said === 'refused' || r.said === 'busy') return
      const b = { slot, held: { from: performance.now(), to: Infinity, what: slot.id }, gone: 'no' as 'no' | 'yes' | 'maybe', sure: r.said === 'ok' }
      of(p).push(b)
      // Three in four are cancelled, so a room stays about half full.
      if (r.said === 'unknown' || rand(4) > 0) {
        b.held.to = performance.now()
        const c = await call(() => data[p].cancel(slot.id))
        b.gone = c.said === 'ok' ? 'yes' : 'maybe'
      } else if (of(p).filter((x) => x.gone === 'no').length > 25) {
        const old = of(p).find((x) => x.gone === 'no') as typeof b
        old.gone = 'maybe'
        old.held.to = performance.now()
        const c = await call(() => data[p].cancel(old.slot.id))
        if (c.said === 'ok') old.gone = 'yes'
      }
    },
    other: (p, k) => data[p].note.set(k),
    check: async (p) => {
      const list = of(p), out: string[] = [], all = await get(() => data[p].audit())
      const slots = new Map(list.map((b) => [b.slot.id, b.slot]))
      const meet = (a: Held, b: Held): boolean => { const x = slots.get(a.what) as Slot, y = slots.get(b.what) as Slot; return x.from < y.to && y.from < x.to }
      const over = twice(list.filter((b) => b.sure).map((b) => b.held), meet)
      if (over > 0) out.push(`${p}: ${over} pairs of bookings held at once that overlap`)
      const kept = Object.entries(all).filter(([k]) => /^b[0-9a-f-]{13}$/.test(k)).map(([, v]) => v as Slot).sort((a, b) => a.from - b.from)
      let bad = 0
      for (let i = 1; i < kept.length; i++) if ((kept[i] as Slot).from < (kept[i - 1] as Slot).to) bad++
      if (bad > 0) out.push(`${p}: ${bad} stored bookings overlap the one before`)
      const lost = list.filter((b) => b.sure && b.gone === 'no' && all[b.slot.id] === undefined).length
      if (lost > 0) out.push(`${p}: ${lost} bookings answered ok are not stored`)
      return out
    },
  }
}

const order = (data: any): Load => {
  const s = new Map<string, { ok: number, maybe: number, sum: number, maybeSum: number }>()
  const of = (p: string) => { let x = s.get(p); if (x === undefined) s.set(p, x = { ok: 0, maybe: 0, sum: 0, maybeSum: 0 }); return x }
  return {
    init: async (p) => { of(p) },
    turn: async (p, call) => {
      const x = of(p)
      const lines = Array.from({ length: 1 + rand(4) }, (_, i) => ({ item: `i${i}`, qty: 1 + rand(3), cents: 100 + rand(900) }))
      // One in ten holds a bad line, its last.
      if (rand(10) === 0) (lines.at(-1) as { qty: number }).qty = 0
      const sum = lines.reduce((n, l) => n + l.qty * l.cents, 0)
      const r = await call(() => data[p].place({ day: p, id: freshId(), lines }))
      if (r.said === 'ok') { x.ok++; x.sum += sum }
      if (r.said === 'unknown') { x.maybe++; x.maybeSum += sum }
    },
    other: (p, k) => data[p].note.set(k),
    check: async (p) => {
      const x = of(p), a = await get(() => data[p].audit()), out: string[] = []
      if (a.half > 0) out.push(`${p}: ${a.half} orders miss lines`)
      if (a.loose > 0) out.push(`${p}: ${a.loose} orders have lines and no head`)
      if (a.total.cents !== a.sum || a.total.count !== a.heads) out.push(`${p}: the total says ${a.total.count} orders, ${a.total.cents}; the rows ${a.heads}, ${a.sum}`)
      if (a.heads < x.ok || a.heads > x.ok + x.maybe) out.push(`${p}: ${a.heads} orders stored, not ${x.ok} to ${x.ok + x.maybe}`)
      return out
    },
  }
}

export const loadOf = (app: string, data: any, fill = 0): Load => {
  switch (app) {
    case 'stock': return stock(data, false)
    case 'slow': return stock(data, true)
    case 'claim': return claim(data)
    case 'rooms': return rooms(data, fill)
    case 'order': return order(data)
    default: throw new Error(`no app ${app}`)
  }
}

export interface Ran {
  readonly calls: number, readonly ok: number, readonly refused: number, readonly busy: number, readonly unknown: number
  /** Calls answered a second, whatever the answer but unknown. */
  readonly rate: number
  readonly p50: number, readonly p99: number, readonly most: number
  readonly others: number
}

/** Runs callers on `parts` for `ms`: closed (`callers`, each waiting for its answer) or open (`rate` a second). */
export const run = async (l: Load, parts: readonly string[], ms: number, o: { callers?: number, rate?: number, others?: number }): Promise<Ran> => {
  const n: Record<Said, number> = { ok: 0, refused: 0, busy: 0, unknown: 0 }
  const took: number[] = []
  const began = performance.now(), end = began + ms
  let due: number | null = null
  const call: Call = async (f) => {
    const at = due ?? performance.now()
    due = null
    let said: Said = 'ok', value: any
    try { value = await f() } catch (e) { said = saidOf(e) }
    n[said]++
    took.push(performance.now() - at)
    return { said, value }
  }
  const pick = (): string => parts[rand(parts.length)] as string
  let others = 0, going = 0
  const paced = async (rate: number, fn: (k: number, at: number) => void): Promise<void> => {
    let k = 0
    while (performance.now() < end) {
      while (began + (k * 1000) / rate <= performance.now()) { fn(k, began + (k * 1000) / rate); k++ }
      await new Promise((ok) => { setTimeout(ok, 1) })
    }
  }
  const jobs: Promise<unknown>[] = []
  if (o.others !== undefined) jobs.push(paced(o.others, (k) => { going++; l.other(pick(), k).then(() => { others++; going-- }, () => { going-- }) }))
  if (o.rate !== undefined) jobs.push(paced(o.rate, (_k, at) => { going++; due = at; l.turn(pick(), call).then(() => { going-- }) }))
  else for (let i = 0; i < (o.callers ?? 64); i++) jobs.push((async () => { while (performance.now() < end) await l.turn(pick(), call) })())
  await Promise.all(jobs)
  const secs = (performance.now() - began) / 1000
  const done = n.ok + n.refused + n.busy
  const rate = done / secs
  for (let i = 0; i < 1000 && going > 0; i++) await new Promise((ok) => { setTimeout(ok, 10) })
  took.sort((a, b) => a - b)
  const at = (q: number): number => Math.round((took[Math.min(took.length - 1, Math.floor(took.length * q))] ?? 0) * 100) / 100
  return { calls: took.length, ...n, rate: Math.round(rate), p50: at(0.5), p99: at(0.99), most: at(1), others }
}
