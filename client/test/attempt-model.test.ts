// The attempts against a plain model of the leaders (client DESIGN 2.4, 2.7). One client writes,
// ties, batches, calls, calls with `retry` and runs `set(fn)` on a few keys, while its links drop, its dials fail, the
// leaders move, its session lapses, its handle is closed, and asks and answers come late, in any
// order, or not at all. The model keeps each stream's mark and kept answers as the kernel does, and
// is written apart from the client on purpose. When the faults stop, each handle must have ended
// once, with what the log says of it. A second table has methods, so its rows change by them alone, and
// a server refuses each write there `methods-only`, on any copy. `stream-numbers.1`, `.2`, `.9` and `.14`,
// `client-sessions.7`, `route-smart.1` and `.2` and `methods.13` each turn it red when switched off.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { FeroError } from '../src/error.ts'
import { type Ack } from '../src/handle.ts'
import { CONFLICT, DONE, GAP, METHODS_ONLY, MOVED, NO_LEADER, RETRY, UNKNOWN } from '../src/codec/code.ts'
import { slotOfStep, slotOfText } from '../src/codec/slot.ts'
import { versionText } from '../src/codec/version.ts'
import { install, seeded, uninstall } from '../src/world.ts'
import { SESSIONS } from '../src/opens.ts'
import { type Opened, open } from '../src/index.ts'
import { type Any, type Got, type Reply, groupOfSlot, layout, MEMBERS, opened, positionBytes, Script, settle } from './script.ts'

/** What the servers keep of one stream in one slot: its mark and its kept answers. */
interface Table { mark: number, kept: Map<number, Reply> }

/** One thing the app issued, and how it ended; a call made with `retry` names its deadline, and when it ended. */
interface Issue { id: number, key: string, kind: 'write' | 'call' | 'retry' | 'fn', until: number, at: number, ends: number, ok: boolean, value: unknown }

const DISK_FULL = 71
const LAPSED = 60
/** The span a server ends a lease at. */
const LEASE_MS = 3_000
/** The longest tick. */
const LONG = 2_000

/** One run of `steps` steps from `seed`; with `methods`, on a table that methods alone change. */
const run = async (seed: number, steps: number, methods: boolean): Promise<void> => {
  const fill = seeded(BigInt(seed))
  const word = new Uint8Array(4)
  /** A whole number below `n`. */
  const below = (n: number): number => {
    fill(word)
    return new DataView(word.buffer).getUint32(0) % n
  }
  const one = <T>(xs: readonly T[]): T => xs[below(xs.length)] as T
  const s = new Script({ lease: true, sessionMs: LEASE_MS })
  let f: Opened | null = await opened(s)
  s.auto.writes = false
  s.auto.calls = false
  /** The lease rows by session: the version, and when it was last written. */
  const leases = new Map<bigint, { seq: number, at: number }>()
  const ended = new Set<bigint>()
  let leaseSeq = 0
  // The register went before the model took the servers' place.
  leases.set(s.client.session.id, { seq: s.book(SESSIONS).seq.get(slotOfText([...s.book(SESSIONS).rows.keys()][0] as string)) as number, at: 0 })
  const lapse = (): void => {
    for (const [id, l] of leases) {
      if (s.now - l.at <= LEASE_MS) continue
      leases.delete(id)
      ended.add(id)
    }
  }

  const tables = new Map<string, Table>()
  /** Every write taken, in the order taken: its issue, its key, its stream, slot and number. */
  const log: { stream: bigint, id: number, key: string, slot: number, number: number, version: string }[] = []
  const ran = new Map<number, number>()
  const leads = [0, 1]
  /** The asks on their way to a leader, and the calls that run. */
  const late: Got[] = []
  const runs: { got: Got, table: Table, row: string, id: number }[] = []
  /** The call at `at` ends, or the one of its row taken first: a row's calls run one after another. */
  const ends = (at: number): void => {
    const row = runs[at]?.row
    const [c] = row === undefined ? [] : runs.splice(runs.findIndex((x) => x.row === row), 1)
    if (c !== undefined) s.reply(c.got, { code: 0, result: { value: c.id } })
  }
  let calm = false

  /** Whether an ask is to `#sessions`, the lease's own. */
  const isLease = (g: Got): boolean => g.ask.resource.every((b, k) => b === s.idOf(SESSIONS)[k])

  /** The leader judges an ask, as crates/kernel/src/judge.rs does. */
  const judge = (g: Got): void => {
    const a = g.ask
    if (methods && a.kind !== 'call' && !isLease(g)) return void s.reply(g, { code: METHODS_ONLY })
    const n = a.numbers
    const item = a.item
    const write = item !== null && item.kind === 'write' ? item.write.change : null
    const first = (write === null ? a.rows[0] : write.rows[0]) as string
    const slot = slotOfStep(first)
    const at = `${isLease(g) ? SESSIONS : ''}/${n.stream}/${slot}`
    let t = tables.get(at)
    if (t === undefined) tables.set(at, t = { mark: 0, kept: new Map() })
    const number = Number(n.number)
    const say = (r: Reply): void => { s.reply(g, r) }
    if (isLease(g)) {
      assert.ok(item !== null && item.kind === 'write')
      if (number <= t.mark) return say(t.kept.get(number) ?? { code: 0, skipped: true })
      if (Number(n.before) > t.mark) return say({ code: GAP })
      const guard = item.write.guard
      const row = leases.get(n.stream as bigint)
      if (guard.kind === 'version' && guard.version.seq !== row?.seq) {
        assert.ok(ended.has(n.stream as bigint), `seed ${seed}: a renew names a version its row never had`)
        return say({ code: CONFLICT, current: { epoch: 0, seq: ++leaseSeq + 1_000 } })
      }
      const seq = ++leaseSeq + 1_000
      leases.set(n.stream as bigint, { seq, at: s.now })
      t.mark = number
      t.kept.set(number, { code: DONE, version: { epoch: 0, seq } })
      return say({ code: DONE, version: { epoch: 0, seq } })
    }
    if (!calm && below(12) === 0) return say({ code: DISK_FULL, retryAfter: 0 })
    if (number <= t.mark) return say(t.kept.get(number) ?? { code: 0, skipped: true })
    if (ended.has(n.stream as bigint)) return say({ code: LAPSED })
    if (Number(n.before) > t.mark) return say({ code: GAP })
    if (item !== null && item.kind === 'write' && item.write.tie === true && !leases.has(n.stream as bigint)) return say({ code: RETRY, retryAfter: 0 })
    // A write behind a live call of its writer to the row; a call there is taken (`stream-numbers.16`).
    if (a.kind !== 'call' && runs.some((x) => x.table === t && x.row === first)) return say({ code: RETRY, retryAfter: 0 })
    if (a.kind === 'call') {
      t.mark = number
      t.kept.set(number, { code: 0, skipped: true })
      const id = (a.call?.arg as { id: number }).id
      ran.set(id, (ran.get(id) ?? 0) + 1)
      runs.push({ got: g, table: t, row: first, id })
      return
    }
    for (const k of t.kept.keys()) if (k < Number(n.floor)) t.kept.delete(k)
    const guard = item !== null && item.kind === 'write' ? item.write.guard : { kind: 'none' as const }
    const row = s.book().rows.get(first)
    const fails = guard.kind === 'version' ? guard.version.seq !== row?.version.seq : guard.kind === 'absent' ? row !== undefined : false
    if (fails || (!calm && guard.kind === 'none' && below(8) === 0)) {
      const no: Reply = { code: CONFLICT, current: { epoch: 0, seq: s.book().seq.get(slot) ?? 0 } }
      if (a.copy > 0) {
        t.mark = number
        t.kept.set(number, no)
      }
      return say(no)
    }
    assert.ok(write !== null)
    const changes = [write, ...(a.more ?? []).map((x) => { assert.ok(x.kind === 'write'); return x.write.change })]
    const seqs = s.commit(changes).recs.map((r) => (r.rec as { seq: number }).seq)
    const last = seqs.at(-1) as number
    t.mark = number
    t.kept.set(number, { code: 0, version: { epoch: 0, seq: last } })
    log.push({ stream: n.stream as bigint, id: (write.value as { id: number }).id, key: first, slot, number, version: versionText(0, last) })
    say({ code: 0, version: { epoch: 0, seq: last }, ...(seqs.length > 1 ? { result: { value: seqs.map((q) => [positionBytes(0, q)]) } } : {}) })
  }

  /** The server at an ask's link takes it: it leads, or it sends the ask on, or it says who leads. */
  let seen = s.got.length
  const take = (): void => {
    for (; seen < s.got.length; seen++) {
      const g = s.got[seen] as Got
      if (g.ask.kind === 'hint') continue
      const item = g.ask.item
      const first = (item !== null && item.kind === 'write' ? item.write.change.rows[0] : g.ask.rows[0]) as string
      const lead = MEMBERS[leads[groupOfSlot(slotOfText(first))] as number]
      if (!calm && below(4) === 0) late.push(g)
      else if (isLease(g) || g.address === lead) judge(g)
      else if (calm) s.reply(g, { code: MOVED, where: lead as string, retryAfter: 0 })
      else {
        const r = below(5)
        if (r === 0) late.push(g)
        else if (r === 1) s.reply(g, { code: MOVED, where: one(MEMBERS), retryAfter: 0 })
        else if (r === 2) s.reply(g, { code: NO_LEADER, retryAfter: 0 })
        else if (r === 3) s.reply(g, { code: RETRY, retryAfter: below(2) * 20 })
        else s.reply(g, { code: UNKNOWN })
      }
    }
  }
  const go = async (): Promise<void> => {
    lapse()
    for (let i = 0; i < 6; i++) {
      take()
      s.flush()
      s.pump()
      await settle()
    }
  }

  const keys = ['k0', 'k1', 'k2', 'k3']
  const issues: Issue[] = []
  const issue = (): void => {
    if (f === null) return
    const id = issues.length
    const kind = one(['call', 'retry', 'write', 'write', 'write', 'fn'] as const)
    const key = kind === 'fn' ? 'n0' : one(keys)
    const timeout = one([200, 5_000, 60_000])
    const x: Issue = { id, key, kind, until: s.now + timeout, at: 0, ends: 0, ok: false, value: undefined }
    const form = below(4)
    issues.push(x)
    const h = kind === 'fn' ? f.set([key], (now: { c: number } | undefined) => ({ id, c: (now?.c ?? 0) + 1 }))
      : kind === 'call' ? (f.data as Any)[key].add({ id })
      : kind === 'retry' ? (f.data as Any)[key].add({ id }, { retry: true, timeout })
      : form === 0 ? f.set([key], { id }, { while: 'session' })
      : form === 1 ? f.batch([{ key: [key], value: { id } }, { key: [key, 'more'], value: id }])
      : f.set([key], { id })
    const end = (ok: boolean) => (value: unknown): void => {
      x.ends++
      x.at = s.now
      x.ok = ok
      x.value = value
    }
    h.then(end(true), end(false))
  }

  let opening = false
  const reopen = (): void => {
    opening = true
    void open('orders', { hosts: ['a', 'b', 'c'] }, s.client).then((x) => { opening = false; f = x })
  }
  for (let i = 0; i < steps; i++) {
    const r = below(20)
    if (r < 8) issue()
    else if (r < 10) {
      // One of the last three links an ask went out on; dropped before, it is a drop said twice.
      const links = [...new Set(s.got.map((g) => g.link))].slice(-3)
      s.drop(one(links))
    } else if (r === 10) {
      leads[below(2)] = below(3)
      s.check = layout(below(3), below(3))
    } else if (r === 16 && f !== null && below(3) === 0) {
      void f.close()
      f = null
      reopen()
    } else if (r === 11) {
      const a = one(MEMBERS)
      if (!s.refuse.delete(a) && s.refuse.size < 2) s.refuse.add(a)
    } else if (r < 15) {
      const got = late.splice(below(late.length + 1), 1)[0]
      if (got !== undefined) judge(got)
    } else if (r === 15) {
      ends(below(runs.length + 1))
    } else {
      s.tick(one([1, 10, 60, 300, LONG]))
      await settle()
    }
    if (below(3) > 0) await go()
  }

  // The faults stop, but what is on its way still comes.
  calm = true
  s.refuse.clear()
  s.check = layout(leads[0], leads[1])
  for (let i = 0; i < 400 && (s.client.waits() || opening || issues.some((x) => x.ends === 0) || late.length > 0 || runs.length > 0); i++) {
    const got = late.shift()
    if (got !== undefined) judge(got)
    ends(0)
    s.tick(100)
    await go()
  }

  assert.deepEqual(s.faults, [], `seed ${seed}: no link fault`)
  const last = new Map<string, number>()
  for (const l of log) {
    const at = `${l.stream}/${l.slot}`
    assert.ok(l.number > (last.get(at) ?? 0), `seed ${seed}: write ${l.id} landed after a later one of its slot`)
    last.set(at, l.number)
  }
  for (const x of issues) {
    const what = `seed ${seed}: ${x.kind} ${x.id}`
    assert.equal(x.ends, 1, `${what} ended ${x.ends} times`)
    const call = x.kind === 'call' || x.kind === 'retry'
    const took = call ? ran.get(x.id) ?? 0 : log.filter((l) => l.id === x.id).length
    // One made with `retry` may run again after each loss, until its deadline, and ends by the tick past it.
    if (x.kind === 'retry') assert.ok(x.at < x.until + LONG, `${what} ended ${x.at - x.until} ms past its deadline`)
    else assert.ok(took <= 1, `${what} taken ${took} times`)
    if (methods && !call) assert.ok(!x.ok && took === 0, `${what} taken where methods alone write`)
    if (x.ok) {
      assert.ok(took >= 1, `${what} done, and never taken`)
      if (call) assert.equal(x.value, x.id, what)
      else {
        const ack = (Array.isArray(x.value) ? x.value.at(-1) : x.value) as Ack
        assert.ok(ack.skipped === undefined, `${what} skipped`)
        if (ack.version !== undefined) assert.equal(ack.version, log.find((l) => l.id === x.id)?.version, what)
      }
    } else {
      const e = x.value
      if (!(e instanceof FeroError)) throw e
      if (e.outcome === 'refused') assert.equal(took, 0, `${what} refused ${e.code}, and taken`)
      // A loss alone never ends a call made with `retry`: its deadline does, or its handle's close.
      if (x.kind === 'retry') assert.notEqual(e.code, 'unknown', what)
    }
  }
  const fns = log.filter((l) => l.key === 'n0')
  const c = (s.book().rows.get('n0')?.value as { c: number } | undefined)?.c ?? 0
  assert.equal(c, fns.length, `seed ${seed}: each set(fn) taken counts one`)
}

/** `seeds` runs, the client's own draws, its session's id among them, from the seed too. */
const runs = async (seeds: number, methods: boolean): Promise<void> => {
  for (let seed = 1; seed <= seeds; seed++) {
    install({ now: () => 0, fill: seeded(BigInt(seed)), binds: () => true })
    await run(seed, 120, methods).finally(uninstall)
  }
}

test('writes, batches, calls and set(fn) under dropped links, moved leaders, lapses and late asks: each ends once, as the log says, and lands in the order made', () => runs(25, false))
test('on a table with methods, each call still ends once though writes beside it are refused on a later copy', () => runs(25, true))
