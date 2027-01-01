// R-judge (server/derive/DESIGN.md 5.4): the deriver's lives against a target that judges as the
// kernel does (crates/kernel/src/judge.rs): `gap`, repeats, refusals logged or not, a full disk. The
// target's log is the check: each write `fn` plans for a record is judged there once and no more.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { type Got, type Reply, Script, opened, settle } from '../../../client/test/script.ts'
import { type Opened } from '../../../client/src/index.ts'
import { CONFLICT, GAP, RETRY, UNKNOWN } from '../../../client/src/codec/code.ts'
import { type AskWrite } from '../../../client/src/codec/ask.ts'
import { slotOfText } from '../../../client/src/codec/slot.ts'
import { versionText } from '../../../client/src/codec/version.ts'
import { Copy } from './copy.ts'
import { SRC, Source, field, gone, set } from './source.ts'
import { homeSlot } from '../issue.ts'
import { type MarkAt } from '../marks.ts'
import { type Given, type Loop, start } from '../derive.ts'
import { type Around } from '../rows.ts'
import { type Change } from '../../../client/src/codec/change.ts'

const TARGET = 'totals'
const NAME = 'by-day'
/** `disk-full`'s code (SHAPES 11.7). */
const DISK_FULL = 71

/** One record of the target's log: a write taken, one refused on the row, or a bare mark. */
interface Landed { readonly stream: bigint, readonly slot: number, readonly number: bigint, readonly what: string }

const same = (a: Uint8Array, b: Uint8Array): boolean => a.every((x, i) => x === b[i])

/** What a write asks, as text: a set or a remove, its key and its value. */
const textOf = (w: AskWrite): string => `${w.change.type} ${[...w.change.rows, ...w.change.path].join('/')} ${JSON.stringify(w.change.value)}`

/** The target's one leader: it judges each ask in the order it comes, as the kernel's judge does. */
class Judge {
  readonly log: Landed[] = []
  /** Each stream's mark and kept answers, by stream and slot. */
  readonly #streams = new Map<string, { mark: bigint, readonly kept: Map<bigint, Reply> }>()
  /** Each row's version, by its first step. */
  readonly #rows = new Map<string, number>()
  /** While the disk is full a data write is refused at the door, and a remove or a bare mark is not (HEAL 2.11). */
  full = false

  ask(g: Got): Reply {
    const { item, numbers } = g.ask
    if (item === null || numbers.mark !== true) throw new Error('the target is sent marked writes and bare marks alone')
    if (item.kind === 'write' && this.full && item.write.change.type !== 'remove') return { code: DISK_FULL, retryAfter: 1000 }
    const slot = item.kind === 'mark' ? item.slot : slotOfText(item.write.change.rows[0] as string)
    const { stream, number, before, floor } = numbers as { stream: bigint, number: bigint, before: bigint, floor: bigint }
    const at = `${stream}:${slot}`
    let s = this.#streams.get(at)
    if (s === undefined) this.#streams.set(at, s = { mark: 0n, kept: new Map() })
    if (number <= s.mark) return s.kept.get(number) ?? { code: 0, skipped: true }
    if (before > s.mark) return { code: GAP }
    let r: Reply = { code: 0 }
    let what = 'bare'
    if (item.kind === 'write') {
      const row = item.write.change.rows[0] as string
      const { guard } = item.write
      what = textOf(item.write)
      const version = this.#rows.get(row) ?? 0
      if (guard.kind === 'version' && guard.version.seq !== version) r = { code: CONFLICT, current: { epoch: 0, seq: version } }
      else {
        this.#rows.set(row, version + 1)
        r = { code: 0, version: { epoch: 0, seq: version + 1 } }
      }
    }
    s.mark = number
    for (const n of s.kept.keys()) if (n < floor) s.kept.delete(n)
    s.kept.set(number, r)
    this.log.push({ stream, slot, number, what })
    return r
  }

  /** The marks of the log's first `upTo` records, as a copy that applied them reads them. */
  marks(upTo = this.log.length): MarkAt[] {
    const out = new Map<string, MarkAt>()
    for (const x of this.log.slice(0, upTo)) out.set(`${x.stream}:${x.slot}`, { slot: x.slot, stream: x.stream, mark: x.number })
    return [...out.values()]
  }

  /** The writes judged, each its source slot and record, and what it asked. */
  writes(): string[] {
    return this.log.filter((x) => x.what !== 'bare').map((x) => `${x.stream & 0xfffn}:${x.number >> 8n} ${x.what}`)
  }
}

/** One server's deriver: its client, its copy of the target, its reader of the source, its loop. */
interface Server {
  readonly s: Script
  readonly g: Copy
  readonly t: Opened
  readonly src: Source
  readonly loop: Loop
  readonly said: string[]
  /** Answers not yet given, by the ask they answer. */
  readonly answers: [Got, Reply][]
  /** How many of the client's asks the target has judged. */
  judged: number
}

/** Derives on a server: its first loop, or the next once the one before has stopped. */
const again = ({ s, g, t, src, said }: Omit<Server, 'loop'>, fn: (e: Given, t: Opened, rows?: Around) => unknown, grouped: false | null = null): Loop => start({
  client: s.client, target: s.client.resource(TARGET, ['a']), local: g.local,
  source: { name: 'orders', id: SRC, groups: 2 }, feed: src, fn: (e, rows) => fn(e, t, rows), name: NAME, grouped,
  print: () => undefined, say: (line) => { said.push(line) },
})

/** A server that derives. */
const deriver = async (judge: Judge, fn: (e: Given, t: Opened, rows?: Around) => unknown, grouped: false | null = null): Promise<Server> => {
  const s = new Script()
  const t = await opened(s, TARGET)
  s.auto.writes = false
  const g = new Copy()
  const src = new Source()
  const said: string[] = []
  g.marks = judge.marks()
  const w = { s, g, t, src, said, answers: [], judged: 0 }
  return { ...w, loop: again(w, fn, grouped) }
}

/** The asks to the target the leader has not judged, in the order sent. */
const waiting = (w: Server): Got[] => {
  const id = w.s.idOf(TARGET)
  return w.s.got.slice(w.judged).filter((g) => g.ask.kind === 'write' && same(g.ask.resource, id))
}

/** Rounds in which the leader judges and answers all it was sent, and the copy catches up. */
const go = async (w: Server, judge: Judge, rounds = 12): Promise<void> => {
  for (let i = 0; i < rounds; i++) {
    w.s.pump()
    await settle()
    const asks = waiting(w)
    w.judged = w.s.got.length
    for (const g of asks) w.s.reply(g, judge.ask(g))
    w.s.flush()
    await settle()
    w.s.tick(1)
    w.g.marks = judge.marks()
    w.src.serve()
    await settle()
  }
}

const quiet = (p: PromiseLike<unknown>): void => { p.then(undefined, () => undefined) }

/** A source row of group 0, and a target row. */
const K = 'k0'
const OUT = 'o0'
const S = slotOfText(K)

test('a write refused disk-full is not passed by a remove sent after it: its record runs again and lands (derive-loop.9)', async () => {
  const judge = new Judge()
  const w = await deriver(judge, (e, t) => {
    if (e.value === 'new') quiet(t.set([OUT], { b: 1 }, { from: e }))
    else if (e.value === 'gone') quiet(t.remove([OUT, 'b'], { from: e }))
    else quiet(t.set([OUT, 'a'], e.value, { from: e }))
  })
  w.src.commit(0, [set(K, 'new')])
  await go(w, judge)
  assert.deepEqual(judge.writes(), [`${S}:1 update ${OUT} {"b":1}`])
  // The disk fills: record 2's set is refused, and record 3's remove, already sent, would be taken.
  judge.full = true
  w.src.commit(0, [set(K, 2), set(K, 'gone')])
  await go(w, judge)
  assert.match(w.said[0] ?? '', /ended a life: .*disk-full/)
  // Space is back: the next life runs from the marks.
  judge.full = false
  w.loop.tick(Number.MAX_SAFE_INTEGER)
  await go(w, judge)
  assert.deepEqual(judge.writes(), [`${S}:1 update ${OUT} {"b":1}`, `${S}:2 update ${OUT}/a 2`, `${S}:3 remove ${OUT}/b undefined`])
  await w.loop.stop()
})

test('a write refused disk-full after its life has ended is not passed either: fn threw, or the deriver was stopped (derive-loop.9)', async () => {
  for (const how of ['threw', 'stopped']) {
    const judge = new Judge()
    let throws = how === 'threw'
    const fn = (e: Given, t: Opened): void => {
      if (e.value === 'new') quiet(t.set([OUT], { b: 1 }, { from: e }))
      else if (e.value === 'gone') quiet(t.remove([OUT, 'b'], { from: e }))
      else if (e.value !== 'last') quiet(t.set([OUT, 'a'], e.value, { from: e }))
      else if (throws) throw new Error('fn threw')
    }
    const w = await deriver(judge, fn)
    w.src.commit(0, [set(K, 'new')])
    await go(w, judge)
    // Records 2 and 3 are sent and not judged when the life ends.
    w.src.commit(0, [set(K, 2), set(K, 'gone'), set(K, 'last')])
    w.src.serve()
    await settle()
    if (how === 'stopped') await w.loop.stop()
    judge.full = true
    await go(w, judge)
    judge.full = false
    throws = false
    w.loop.tick(Number.MAX_SAFE_INTEGER)
    const next = how === 'stopped' ? { ...w, loop: again(w, fn) } : w
    await go(next, judge)
    assert.deepEqual(judge.writes(), [`${S}:1 update ${OUT} {"b":1}`, `${S}:2 update ${OUT}/a 2`, `${S}:3 remove ${OUT}/b undefined`], how)
    await next.loop.stop()
  }
})

// A record's writes: a function of its value alone, as `fn` owes (2.1).

/** Target rows, the last in the home slot. */
const ROWS = ((): string[] => {
  const out = ['o0', 'o1', 'o2', 'o3']
  for (let i = 0; ; i++) if (slotOfText(`h${i}`) === homeSlot(NAME)) return [...out, `h${i}`]
})()

interface Planned { readonly row: string, readonly field: string, readonly value: number | null, readonly version: number | null }

const plan = (v: number): Planned[] => Array.from({ length: v % 4 }, (_, i) => {
  const n = v * 31 + i * 17
  return {
    row: ROWS[n % ROWS.length] as string, field: 'abc'[n % 3] as string,
    value: n % 5 === 0 ? null : v, version: n % 7 === 0 ? n % 4 : null,
  }
})

const plannedText = (p: Planned): string => (p.value === null ? `remove ${p.row}/${p.field} undefined` : `update ${p.row}/${p.field} ${p.value}`)

/** A generator of whole numbers below `n`, the same for a seed each time. */
const dice = (seed: number): ((n: number) => number) => {
  let x = seed * 2654435761 >>> 0
  return (n) => {
    x = Math.imul(x ^ (x >>> 15), 1 | x) + 0x6d2b79f5 >>> 0
    return ((x ^ (x >>> 14)) >>> 0) % n
  }
}

/** Source rows of both groups. */
const KEYS = ['k0', 'k1', 'k2', 'k3']

/**
 * One seed: one server or two derive under one name while the source grows. The leader judges late
 * and answers in any order, answers are lost, the disk fills and frees, `fn` throws now and then,
 * a server dies with asks under way, and a deriver is stopped and derives again on its client.
 * With `rows`, the source's rows are set, written in part and removed, and `fn` must be given each
 * record's row after and before as a plain fold has them, whichever life runs it.
 */
const chaos = async (seed: number, rows = false): Promise<void> => {
  const roll = dice(seed)
  const judge = new Judge()
  const want: string[] = []
  const batches: [number, Change][] = []
  /** The source's rows now, and each record's row after and before it. */
  const table = new Map<string, Readonly<Record<string, number>>>()
  const around = new Map<string, { row: unknown, prev: unknown }>()
  const grouped = rows ? false : null
  const drawn = (k: string, v: number): Change => {
    const how = table.has(k) ? roll(5) : 0
    return how < 2 ? set(k, { n: v }) : how === 2 ? gone(k) : how === 3 ? gone(k, 'm') : field(k, v % 2 === 0 ? 'n' : 'm', v)
  }
  const put = (k: string, { type, path: [f], value }: Change): { row: unknown, prev: unknown } => {
    const prev = table.get(k)
    const { [String(f)]: _, ...rest } = prev ?? {}
    const row = f === undefined ? value as Readonly<Record<string, number>> | undefined : type === 'remove' ? rest : { ...rest, [f]: value as number }
    if (row === undefined) table.delete(k)
    else table.set(k, row)
    return { row, prev }
  }
  const seqs = new Map<number, number>()
  let calm = false
  let runs = 0
  /** What a record's writes are planned from. */
  const seenIn = (a: { row: unknown, prev: unknown }): number => (((a.row as { n?: number } | undefined)?.n ?? 1) * 7 + ((a.prev as { n?: number } | undefined)?.n ?? 3)) % 1000
  const fn = async (e: Given, t: Opened, given?: Around): Promise<void> => {
    runs++
    if (rows) assert.deepEqual({ ...given }, around.get(`${e.partition} ${e.version}`), `seed ${seed}: the row after and before ${e.partition}'s record ${e.version}`)
    const value = rows ? seenIn(given as Around) : e.value as number
    const fails = !calm && roll(25) === 0
    const waits = !calm && roll(6) === 0
    for (const [i, p] of plan(value).entries()) {
      if (fails && i === 1) break
      const opts = p.version === null ? { from: e } : { from: e, if: { version: versionText(0, p.version) } }
      const h = p.value === null ? t.remove([p.row, p.field], opts) : t.set([p.row, p.field], p.value, opts)
      quiet(h)
      if (waits) await h.then(() => undefined, () => undefined)
    }
    if (fails) throw new Error('fn threw')
  }
  const make = async (): Promise<Server> => {
    const w = await deriver(judge, fn, grouped)
    for (const [group, c] of batches) w.src.commit(group, [c])
    return w
  }
  const servers = [await make()]
  if (seed % 2 === 0) servers.push(await make())
  /** The asks of dead servers still under way, each server's in its order. */
  const ghosts: Got[][] = []
  const step = async (n: number): Promise<void> => {
    const w = servers[n] as Server
    w.s.pump()
    await settle()
    // A prefix of what waits is judged: a link keeps its order.
    const asks = waiting(w)
    const upTo = calm ? asks.length : roll(asks.length + 1)
    for (const g of asks.slice(0, upTo)) {
      const how = calm ? 9 : roll(12)
      if (how === 0) w.answers.push([g, { code: RETRY }])
      else if (how === 1) w.answers.push([g, { code: UNKNOWN }])
      else {
        const r = judge.ask(g)
        w.answers.push([g, how === 2 ? { code: UNKNOWN } : r])
      }
    }
    const last = asks[upTo - 1]
    if (last !== undefined) w.judged = w.s.got.indexOf(last) + 1
    for (let i = calm ? w.answers.length : roll(w.answers.length + 1); i > 0; i--) {
      const [g, r] = w.answers.splice(roll(w.answers.length), 1)[0] as [Got, Reply]
      w.s.reply(g, r)
    }
    w.s.flush()
    await settle()
    w.s.tick(roll(60))
    if (calm || roll(3) === 0) w.g.marks = judge.marks()
    if (calm || roll(3) > 0) w.src.serve()
    if (calm || roll(3) === 0) w.loop.tick(Number.MAX_SAFE_INTEGER)
    await settle()
  }
  for (let i = 0; i < 90; i++) {
    if (roll(3) > 0) {
      const k = KEYS[roll(KEYS.length)] as string
      const s = slotOfText(k)
      const v = roll(1000)
      const q = (seqs.get(s) ?? 0) + 1
      seqs.set(s, q)
      const c = rows ? drawn(k, v) : set(k, v)
      const a = rows ? put(k, c) : null
      if (a !== null) around.set(`${k} ${versionText(0, q)}`, a)
      for (const p of plan(a === null ? v : seenIn(a))) want.push(`${s}:${q} ${plannedText(p)}`)
      batches.push([s < 2048 ? 0 : 1, c])
      for (const w of servers) w.src.commit(s < 2048 ? 0 : 1, [c])
    }
    if (roll(12) === 0) judge.full = !judge.full
    const n = roll(servers.length)
    const w = servers[n] as Server
    const how = roll(40)
    if (how === 0) {
      ghosts.push(waiting(w))
      servers[n] = await make()
    } else if (how === 1) {
      await w.loop.stop()
      servers[n] = { ...w, loop: again(w, fn, grouped) }
    }
    const ghost = ghosts[roll(ghosts.length + 1)]
    if (ghost !== undefined && ghost.length > 0) judge.ask(ghost.shift() as Got)
    await step(roll(servers.length))
  }
  calm = true
  judge.full = false
  for (let i = 0; i < 40; i++) for (const n of servers.keys()) await step(n)
  assert.deepEqual(judge.writes().sort(), want.sort(), `seed ${seed}: each write of each record judged once`)
  // Every record is done and marked so: a server that derives next runs none again (V5-53).
  for (const w of servers) await w.loop.stop()
  runs = 0
  servers.splice(0, servers.length, await make())
  for (let i = 0; i < 10; i++) await step(0)
  assert.equal(runs, 0, `seed ${seed}: a record ran again after its writes were all in`)
  await (servers[0] as Server).loop.stop()
}

test('under faults of every kind, each write of each record is judged once, and a restart after runs none (derive-loop.1, derive-loop.9)', async () => {
  for (let seed = 1; seed <= 30; seed++) await chaos(seed)
  // In these a write is refused for want of disk in the turn that sends the slot's next write:
  // passed over as a hole, it was lost (stream-numbers.2).
  for (const seed of [268, 397, 419, 435, 586]) await chaos(seed)
})

test('with rows, fn is given each record\'s row after and before it, the same in every life that runs it (derive-rows.1, derive-rows.2)', async () => {
  for (let seed = 1; seed <= 30; seed++) await chaos(seed, true)
})
