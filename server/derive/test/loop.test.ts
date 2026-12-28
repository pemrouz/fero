// R-loop (server/derive/DESIGN.md 5.4): the deriver's lives, on the client's scripted server,
// the hand-made `#groups` and a hand-made source behind a stub of call
// 3. Each test names the rule it holds; tools/bite.mjs switches each off in turn and
// needs some test here red.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { type Script, settle, settled } from '../../../client/test/script.ts'
import { type Opened } from '../../../client/src/index.ts'
import { GROUPS } from '../../../client/src/key.ts'
import { EXPIRED, RETRY } from '../../../client/src/codec/code.ts'
import { FeroError } from '../../../client/src/error.ts'
import { type Change } from '../../../client/src/codec/change.ts'
import { type Sub } from '../../../client/src/codec/flow.ts'
import { soon } from '../../../client/src/world.ts'
import { versionText } from '../../../client/src/codec/version.ts'
import { slotOfText } from '../../../client/src/codec/slot.ts'
import { QUEUE_MOST } from '../../../client/src/queue.ts'
import { type Groups, server } from './groups.ts'
import { SRC, Source, field, set } from './source.ts'
import { hid, namePart, partitionOf, sid } from '../issue.ts'
import { claimRow, homeSlot } from '../marks.ts'
import { type Entry, type Loop, options, start } from '../derive.ts'
import { type Fed, type Feed } from '../reader.ts'

const TARGET = 'totals'
const NAME = 'by-day'
const H = namePart(NAME)
const HOME = homeSlot(NAME)
const SOURCE = 'orders'

/** Source keys: two of group 0 in distinct slots, one of group 1. */
const keysIn = (group: number, n: number): string[] => {
  const out: string[] = []
  const seen = new Set<number>()
  for (let i = 0; out.length < n; i++) {
    const k = `k${i}`
    const s = slotOfText(k)
    if ((s < 2048 ? 0 : 1) === group && !seen.has(s)) {
      seen.add(s)
      out.push(k)
    }
  }
  return out
}
const [A0, A1] = keysIn(0, 2) as [string, string]
const [B0] = keysIn(1, 1) as [string]
const SA0 = slotOfText(A0)
const SA1 = slotOfText(A1)

/** A target key whose slot is not home. */
const OUT = ((): string => {
  for (let i = 0; ; i++) if (slotOfText(`o${i}`) !== HOME) return `o${i}`
})()

interface World {
  s: Script
  g: Groups
  t: Opened
  src: Source
  loop: Loop
  said: string[]
  printed: unknown[]
  /** Codes the target answers its next marked writes with, in order; `done` after. */
  codes: number[]
  /** What `go` holds back: `#groups`' answers, the takes, the target's answers. */
  hold: { groups: boolean, takes: boolean, target: boolean }
}

/** A deriver `NAME` into `totals` from the source, running `fn`. */
const world = async (fn: (e: Entry, w: World) => unknown, o: { before?: (w: Omit<World, 'loop'>) => void } = {}): Promise<World> => {
  const { s, g, t } = await server()
  const base = { s, g, t, src: new Source(), said: [] as string[], printed: [] as unknown[], codes: [] as number[], hold: { groups: false, takes: false, target: false } }
  o.before?.(base)
  g.take()
  const w = base as World
  w.loop = start({
    client: s.client, target: s.client.resource(TARGET, ['a']), groups: s.client.resource(GROUPS, ['a']), local: g.local,
    source: { name: SOURCE, id: SRC, groups: 2 }, feed: w.src, fn: (e) => fn(e, w), name: NAME,
    print: (_where, e) => { w.printed.push(e) }, say: (line) => { w.said.push(line) },
  })
  return w
}

/**
 * The target's leader: each write ask not yet answered gets an answer, a marked write the next
 * of `codes` (done by default), and each done raises the reader's mark there, as an apply does.
 */
const answerTarget = (w: World): void => {
  const id = w.s.idOf(TARGET)
  for (const got of w.s.got) {
    const a = got.ask
    if (got.answered || a.kind !== 'write' || !a.resource.every((b, i) => b === id[i])) continue
    const item = a.item
    if (item === null || a.numbers.mark !== true) continue
    const code = item.kind === 'mark' ? 0 : (w.codes.shift() ?? 0)
    w.s.reply(got, item.kind === 'mark' || code !== 0 ? { code } : { code, version: { epoch: 0, seq: 1 } })
    if (code !== 0) continue
    const slot = item.kind === 'mark' ? item.slot : slotOfText(item.write.change.rows[0] as string)
    const old = w.g.marks.find((m) => m.slot === slot && m.stream === a.numbers.stream)
    if (old === undefined) w.g.marks.push({ slot, stream: a.numbers.stream, mark: a.numbers.number as bigint })
    else if ((a.numbers.number as bigint) > old.mark) w.g.marks[w.g.marks.indexOf(old)] = { ...old, mark: a.numbers.number as bigint }
  }
  w.s.flush()
}

/** Rounds of the client, `#groups`' and the target's answers, a take and the source's batches. */
const go = async (w: World, rounds = 24): Promise<void> => {
  for (let i = 0; i < rounds; i++) {
    w.s.pump()
    await settle()
    if (!w.hold.groups) w.g.answer()
    if (!w.hold.target) answerTarget(w)
    await settle()
    if (!w.hold.takes) w.g.take()
    w.src.serve()
    await settle()
  }
}

/** The pause between lives, passed. */
const pause = (w: World): void => { w.loop.tick(Number.MAX_SAFE_INTEGER) }

/** A bare mark at home for source slot `s` naming record `q`: what a life that ran it leaves. */
const ranTo = (g: Groups, s: number, q: number): void => {
  g.marks = g.marks.filter((m) => !(m.slot === HOME && m.stream === sid(H, s)))
  g.marks.push({ slot: HOME, stream: sid(H, s), mark: BigInt(q) * 256n + 255n })
}

/** The cursor a SUB names, slot by slot. */
const cursorOf = (x: { sub: Sub }): [number, number][] => x.sub.cursor.map((c) => [c.slot, c.at.seq])

/** The marked writes sent, as [key, number]. */
const writes = (s: Script): [string, bigint][] =>
  s.got.filter((g) => g.ask.kind === 'write' && g.ask.numbers.mark === true && g.ask.item?.kind === 'write')
    .map((g) => [(g.ask.item as { write: { change: Change } }).write.change.rows[0] as string, g.ask.numbers.number as bigint])

test('derive()\'s options: a name, from earliest; what is not built yet is refused bad-arg', () => {
  const t = { name: TARGET }
  const fn = (): void => undefined
  assert.deepEqual(options({}, t, fn), { name: TARGET }, 'the target\'s name by default')
  assert.deepEqual(options({}, t, fn, { name: 'n', from: 'earliest' }), { name: 'n' })
  for (const [src, f, opts] of [[{}, fn, { from: 'latest' }], [{}, fn, { rows: true }], [[{}, {}], fn, {}], [{}, undefined, {}], [{}, fn, { pace: 1 }]] as const) {
    const e = options(src, t, f, opts)
    assert.ok(e instanceof FeroError && e.code === 'bad-arg', `${JSON.stringify(opts)} is refused`)
    assert.match(e.hint ?? '', /not built yet/)
  }
  for (const opts of [{ name: '' }, { name: 3 }, { from: 'now' }, null, [1]]) {
    const e = options({}, t, fn, opts)
    assert.ok(e instanceof FeroError && e.code === 'bad-arg', `${JSON.stringify(opts)} is refused`)
  }
})

test('a life subscribes once a source group, log mode, from the marks; a group with no cursor names its first slot at 0 (derive-loop.1)', async () => {
  const w = await world(() => undefined, { before: (b) => { ranTo(b.g, SA0, 5) } })
  await go(w, 6)
  const subs = w.src.live()
  assert.equal(subs.length, 2)
  const [g0, g1] = [subs.find((x) => x.sub.group === 0), subs.find((x) => x.sub.group === 1)] as [{ sub: Sub }, { sub: Sub }]
  for (const x of [g0, g1]) {
    assert.equal(x.sub.mode, 2, 'log mode')
    assert.equal(x.sub.selector, 1, 'the whole resource')
    assert.deepEqual(x.sub.resource, SRC)
  }
  // Mark (5, 255) names record 5, which runs again: the cursor is 4 (2.4 step 4).
  assert.deepEqual(cursorOf(g0), [[SA0, 4]])
  assert.deepEqual(cursorOf(g1), [[2048, 0]], 'never empty: an empty cursor reads from now')
  assert.notEqual(g0.sub.sub, g1.sub.sub)
  await w.loop.stop()
})

test('fn runs once a change record, in order, with e; records at or below the cursor, outcomes and records again do not run it', async () => {
  const seen: Entry[] = []
  const w = await world((e) => { seen.push(e) }, { before: (b) => {
    ranTo(b.g, SA0, 2)
    b.src.commit(0, [set(A0, 1), set(A0, 2), set(A0, { n: 3 }), { outcome: A1 }, field(A1, 'f', 4)])
    b.src.commit(1, [set(B0, 5)])
  } })
  await go(w, 8)
  // The cursor at A0 is 1: record 1 is dropped, 2 runs again, then 3; A1's outcome only moves its place.
  assert.deepEqual(seen.map((e) => [e.partition, e.version, e.value]), [
    [A0, versionText(0, 2), 2], [A0, versionText(0, 3), { n: 3 }], [A1, versionText(0, 2), undefined], [B0, versionText(0, 1), 5],
  ])
  const e = seen[0] as Entry
  assert.ok(Object.isFrozen(e))
  assert.deepEqual([e.source, e.time, e.rec.type, e.rec.rows], [SOURCE, w.src.time, 'update', [A0]])
  // The same batches again, as a resume's overlap: nothing runs twice.
  for (const x of w.src.live()) x.served = 0
  await go(w, 4)
  assert.equal(seen.length, 4)
  assert.equal(w.loop.lag, 0)
  await w.loop.stop()
})

test('fn is awaited before the next record: a write after its await is taken (derive-loop.2)', async () => {
  const log: string[] = []
  let open: () => void = () => undefined
  const gate = new Promise<void>((ok) => { open = ok })
  const w = await world(async (e, x) => {
    log.push(`start ${e.version}`)
    if (e.value === 1) await gate
    x.t.set([OUT], e.value, { from: e }).then(undefined, () => undefined)
    log.push(`end ${e.version}`)
  }, { before: (b) => { b.src.commit(0, [set(A0, 1), set(A0, 2)]) } })
  await go(w, 6)
  assert.deepEqual(log, [`start ${versionText(0, 1)}`], 'record 2 waits on record 1\'s fn')
  open()
  await go(w, 10)
  assert.deepEqual(log, [`start ${versionText(0, 1)}`, `end ${versionText(0, 1)}`, `start ${versionText(0, 2)}`, `end ${versionText(0, 2)}`])
  assert.deepEqual(writes(w.s), [[OUT, 256n], [OUT, 512n]], 'both writes are taken, each numbered by its record')
  assert.deepEqual(w.said, [])
  await w.loop.stop()
})

test('a failure that is not a refusal ends the life; after the pause the next starts from the marks (derive-loop.9)', async () => {
  const runs: string[] = []
  const w = await world((e, x) => {
    runs.push(e.version)
    x.t.set([OUT], e.value, { from: e }).then(undefined, () => undefined)
  }, { before: (b) => { b.src.commit(0, [set(A0, 1)]) } })
  // Record 1's write is refused wrong-cluster, which leaves no record: the life ends.
  w.codes.push(124)
  await go(w, 10)
  w.src.commit(0, [set(A0, 2)])
  assert.equal(w.loop.counts.lives, 1)
  assert.equal(w.said.length, 1, 'one line')
  assert.match(w.said[0] as string, /ended a life/)
  assert.deepEqual(w.src.live(), [], 'its SUBs are closed')
  const subs = w.src.subs.length
  await go(w, 4)
  assert.equal(w.src.subs.length, subs, 'no life before the pause ends')
  pause(w)
  await go(w, 12)
  assert.equal(w.loop.counts.lives, 2)
  // No mark committed: the next life reads A0 from its start, not from where the last one read.
  const g0 = w.src.subs.slice(subs).find((x) => x.sub.group === 0) as { sub: Sub }
  assert.deepEqual(cursorOf(g0), [[0, 0]])
  assert.deepEqual(runs.slice(0, 1), [versionText(0, 1)])
  assert.ok(runs.filter((v) => v === versionText(0, 1)).length >= 2, 'record 1 runs again in the next life')
  assert.ok(runs.includes(versionText(0, 2)))
  await w.loop.stop()
})

test('fn\'s throw or rejection ends the life, printed; a SUB the server ends does too (derive-loop.9)', async () => {
  let n = 0
  const w = await world(async () => {
    n++
    if (n === 1) throw new Error('fn threw')
    if (n === 2) return Promise.reject(new Error('fn rejected'))
    return undefined
  }, { before: (b) => { b.src.commit(0, [set(A0, 1)]) } })
  await go(w, 6)
  assert.equal(w.printed.length, 1)
  assert.equal(w.loop.counts.lives, 1)
  pause(w)
  await go(w, 8)
  assert.equal(w.printed.length, 2)
  assert.equal(w.loop.counts.lives, 2)
  pause(w)
  await go(w, 8)
  assert.equal(w.loop.counts.lives, 3)
  assert.equal(n, 3)
  w.src.end(1, { code: RETRY, where: null, earliest: null })
  await go(w, 4)
  assert.match(w.said[w.said.length - 1] as string, /ended a life.*code 142/)
  assert.deepEqual(w.src.live(), [], 'the other SUB is closed too')
  pause(w)
  await go(w, 8)
  assert.equal(w.loop.counts.lives, 4)
  await w.loop.stop()
})

test('expired: the marks are read again; at or past the earliest kept record the reader jumps and goes on (derive-loop.6, .7)', async () => {
  const runs: string[] = []
  const w = await world((e) => { runs.push(e.version) }, { before: (b) => { ranTo(b.g, SA0, 2) } })
  await go(w, 6)
  const marksRead = w.g.log.filter((x) => x === 'marks').length
  // Another life (the running twin) ran records 3 to 6 meanwhile: its marks rise.
  ranTo(w.g, SA0, 6)
  w.src.end(0, { code: EXPIRED, where: null, earliest: [{ slot: SA0, at: { epoch: 0, seq: 5 } }] })
  await go(w, 10)
  assert.equal(w.g.log.filter((x) => x === 'marks').length, marksRead + 1, 'read again')
  assert.ok(!w.g.log.includes('point'), 'past the cut at the first read: no fresh point')
  assert.equal(w.loop.counts.lives, 2, 'a new life at once, with no pause')
  assert.equal(w.loop.counts.expired, 0)
  const g0 = w.src.live().find((x) => x.sub.group === 0) as { sub: Sub }
  assert.deepEqual(cursorOf(g0), [[SA0, 5]])
  w.src.commit(0, [set(A0, 1), set(A0, 2), set(A0, 3), set(A0, 4), set(A0, 5), set(A0, 6), set(A0, 7)])
  await go(w, 6)
  assert.deepEqual(runs, [versionText(0, 6), versionText(0, 7)])
  await w.loop.stop()
})

test('expired below the earliest kept record stops for good, one line, and never skips ahead (derive-loop.8)', async () => {
  const w = await world(() => undefined, { before: (b) => { ranTo(b.g, SA0, 2) } })
  await go(w, 6)
  w.src.end(0, { code: EXPIRED, where: null, earliest: [{ slot: SA0, at: { epoch: 0, seq: 5 } }] })
  await go(w, 10)
  assert.equal(w.loop.counts.expired, 1)
  assert.equal(w.loop.counts.lives, 1, 'no life jumps past records it never ran')
  assert.ok(await settled(w.loop.done), 'stopped')
  assert.match(w.said[w.said.length - 1] as string, /stopped \(expired\)/)
  assert.deepEqual(w.src.live(), [])
  pause(w)
  await go(w, 4)
  assert.equal(w.loop.counts.lives, 1)
})

test('a name part another name holds stops the deriver for good', async () => {
  const w = await world(() => undefined, { before: (b) => { b.g.put(partitionOf(TARGET, H), claimRow(H), { name: 'another' }) } })
  await go(w, 10)
  assert.ok(await settled(w.loop.done), 'stopped')
  assert.equal(w.loop.counts.lives, 0)
  assert.deepEqual(w.src.subs, [], 'no SUB')
  assert.match(w.said[0] as string, /stopped: .*another/)
})

test('stop() ends the life, or the pause, starts none and resolves; the old issuer stops first', async () => {
  let open: () => void = () => undefined
  const gate = new Promise<void>((ok) => { open = ok })
  const w = await world(async (e, x) => {
    await gate
    x.t.set([OUT], 1, { from: e }).then(undefined, () => undefined)
  }, { before: (b) => { b.src.commit(0, [set(A0, 1), set(A0, 2)]) } })
  await go(w, 6)
  assert.equal(w.loop.lag, 1, 'record 2 waits')
  const stopped = w.loop.stop()
  await go(w, 2)
  assert.ok(await settled(stopped), 'stop() resolves with fn still waiting')
  assert.deepEqual(w.src.live(), [])
  open()
  await go(w, 4)
  assert.deepEqual(writes(w.s), [], 'a write after the life ended is not sent')
  assert.equal(w.loop.counts.lives, 1)
  // In the pause.
  const p = await world((e, x) => { x.t.set([OUT], 1, { from: e }).then(undefined, () => undefined) }, { before: (b) => { b.src.commit(0, [set(A0, 1)]) } })
  p.codes.push(124)
  await go(p, 10)
  assert.equal(p.loop.counts.lives, 1)
  await p.loop.stop()
  pause(p)
  await go(p, 4)
  assert.equal(p.loop.counts.lives, 1)
})

// Each test below fails with a mistake planted in the loop that no test above catches (6.3).

/** A handle's refusal code, or `done`. */
const codeOf = async (p: PromiseLike<unknown>): Promise<string> => {
  try {
    await p
    return 'done'
  } catch (e) {
    return e instanceof FeroError ? e.code : String(e)
  }
}

/** The bare marks sent, as [output slot, number]. */
const bares = (s: Script, done = false): [number, bigint][] =>
  s.got.filter((g) => g.ask.kind === 'write' && g.ask.item?.kind === 'mark' && ((g.ask.numbers.stream & (1n << 62n)) !== 0n) === done)
    .map((g) => [(g.ask.item as { slot: number }).slot, g.ask.numbers.number as bigint])

test('a record\'s joins are answered before the next record runs; its writes are not awaited', async () => {
  const runs: string[] = []
  const w = await world((e, x) => {
    runs.push(e.version)
    x.t.set([OUT], e.value, { from: e }).then(undefined, () => undefined)
  })
  await go(w, 8)
  assert.equal(w.loop.counts.lives, 1)
  // The join of OUT's slot waits on `#groups`, which does not answer.
  w.hold.groups = true
  w.src.commit(0, [set(A0, 1), set(A0, 2)])
  await go(w, 8)
  assert.deepEqual(runs, [versionText(0, 1)], 'record 2 waits on record 1\'s join')
  // The target holds its answers: no write is answered, yet each record runs.
  w.hold.target = true
  w.hold.groups = false
  await go(w, 8)
  assert.deepEqual(runs, [versionText(0, 1), versionText(0, 2)])
  assert.deepEqual(writes(w.s), [[OUT, 256n], [OUT, 512n]])
  assert.ok(w.s.got.filter((g) => g.ask.item?.kind === 'write' && g.ask.numbers.mark === true).every((g) => !g.answered), 'none answered')
  await w.loop.stop()
})

test('no record runs while as many writes wait for their answers as a client may hold; an answer lets the next run (srchi-marks.13)', async () => {
  let runs = 0
  const w = await world((e, x) => {
    runs++
    x.t.set([OUT], e.value, { from: e }).then(undefined, () => undefined)
  })
  await go(w, 8)
  w.src.commit(0, [set(A0, 0)])
  await go(w, 8)
  assert.equal(runs, 1, 'OUT\'s slot is joined')
  w.hold.target = true
  w.src.commit(0, Array.from({ length: QUEUE_MOST + 10 }, (_, i) => set(A0, i)))
  await go(w, 200)
  assert.equal(runs, 1 + QUEUE_MOST)
  assert.equal(w.loop.lag, 10, 'the rest wait to be run')
  w.hold.target = false
  await go(w, 24)
  assert.equal(runs, 1 + QUEUE_MOST + 10)
  assert.equal(w.loop.lag, 0)
  assert.equal(w.loop.counts.lives, 1)
  await w.loop.stop()
})

test('stop() while the loop waits for room ends the life at once', async () => {
  const w = await world((e, x) => { x.t.set([OUT], e.value, { from: e }).then(undefined, () => undefined) })
  await go(w, 8)
  w.src.commit(0, Array.from({ length: QUEUE_MOST + 10 }, (_, i) => set(A0, i)))
  w.hold.target = true
  await go(w, 200)
  assert.equal(w.loop.lag, 10, 'it waits')
  let over = false
  void w.loop.stop().then(() => { over = true })
  await settle()
  assert.ok(over, 'the writes still wait for their answers')
})

test('fn\'s throw from a plain function ends the life, printed (derive-loop.9)', async () => {
  const w = await world(() => { throw new Error('fn threw') }, { before: (b) => { b.src.commit(0, [set(A0, 1)]) } })
  await go(w, 6)
  assert.equal(w.printed.length, 1)
  assert.match(w.said[0] as string, /ended a life: .*fn threw/)
  assert.deepEqual(w.src.live(), [])
  await w.loop.stop()
})

test('a batch that does not read ends the life at once', async () => {
  const w = await world(() => undefined)
  await go(w, 8)
  const x = w.src.live().find((y) => y.sub.group === 0) as { fed: Fed }
  x.fed.batch({ id: SRC, group: 0 }, new Uint8Array([9, 9, 9]))
  await go(w, 2)
  assert.equal(w.said.length, 1)
  assert.match(w.said[0] as string, /ended a life/)
  assert.deepEqual(w.src.live(), [])
  await w.loop.stop()
})

test('only the server\'s END says expired: a batch that does not read ends the life as a failure, with a pause, and no expired path (subscribe.21)', async () => {
  const w = await world(() => undefined)
  await go(w, 8)
  const x = w.src.live().find((y) => y.sub.group === 0) as { fed: Fed }
  x.fed.batch({ id: SRC, group: 0 }, new Uint8Array([9, 9, 9]))
  await go(w, 6)
  assert.equal(w.loop.counts.jumps, 0, 'not read as expired')
  assert.doesNotMatch(w.said.join('\n'), /no longer keeps/)
  assert.equal(w.loop.counts.lives, 1, 'the next life waits for the pause, as after any failure')
  await w.loop.stop()
})

test('expired ends the reader: nothing read or queued runs after it, and the caller is told (subscribe.22)', async () => {
  let open: () => void = () => undefined
  const gate = new Promise<void>((ok) => { open = ok })
  const runs: string[] = []
  const w = await world(async (e) => {
    runs.push(e.partition)
    await gate
  }, { before: (b) => { b.src.commit(0, [set(A0, 1), set(A1, 1)]) } })
  await go(w, 6)
  const x = w.src.live().find((y) => y.sub.group === 0) as { fed: Fed }
  w.src.end(0, { code: EXPIRED, where: null, earliest: [{ slot: SA0, at: { epoch: 0, seq: 5 } }] })
  // A batch that still arrives on the ended SUB is not read.
  w.src.commit(0, [set(A0, 2)])
  x.fed.batch({ id: SRC, group: 0 }, (w.src.batches[w.src.batches.length - 1] as { bytes: Uint8Array }).bytes)
  open()
  await go(w, 10)
  assert.deepEqual(runs, [A0], 'the record queued behind it never runs')
  assert.equal(w.loop.counts.expired, 1)
  assert.match(w.said.join('\n'), /stopped \(expired\)/, 'told')
  assert.ok(await settled(w.loop.done))
})

test('a SUB the server ends while fn waits ends the life at once; fn\'s later writes are refused', async () => {
  let open: () => void = () => undefined
  const gate = new Promise<void>((ok) => { open = ok })
  let late: PromiseLike<unknown> = Promise.resolve()
  const w = await world(async (e, x) => {
    await gate
    late = x.t.set([OUT], 1, { from: e })
    late.then(undefined, () => undefined)
  }, { before: (b) => { b.src.commit(0, [set(A0, 1)]) } })
  await go(w, 6)
  w.src.end(1, { code: RETRY, where: null, earliest: null })
  await go(w, 2)
  assert.match(w.said[0] as string, /ended a life.*code 142/, 'with fn still waiting')
  assert.deepEqual(w.src.live(), [])
  open()
  await go(w, 4)
  assert.notEqual(await codeOf(late), 'done')
  assert.deepEqual(writes(w.s), [])
  await w.loop.stop()
})

test('a bare mark goes only once the reader is caught up; e is no use once fn has settled', async () => {
  let last: Entry | null = null
  const w = await world((e) => { last = e }, { before: (b) => { b.src.commit(0, [set(A0, 1), set(A0, 2)]) } })
  await go(w, 8)
  // Record 1 ran with record 2 queued: no bare mark for it; record 2 left the reader caught up.
  assert.deepEqual(bares(w.s), [[HOME, 2n * 256n + 255n]])
  // The last record's e, with no record after it.
  assert.equal(await codeOf(w.t.set([OUT], 1, { from: last as unknown as Entry })), 'bad-arg')
  await w.loop.stop()
})

test('an on-row refusal nobody awaited prints one line and the life goes on', async () => {
  const runs: string[] = []
  const w = await world((e, x) => {
    runs.push(e.version)
    // Not awaited, nor caught: the issuer says the line.
    void x.t.set([OUT], e.value, { from: e })
  }, { before: (b) => { b.src.commit(0, [set(A0, 1)]) } })
  w.codes.push(50)
  await go(w, 8)
  w.src.commit(0, [set(A0, 2)])
  await go(w, 6)
  assert.deepEqual(runs, [versionText(0, 1), versionText(0, 2)])
  assert.equal(w.loop.counts.lives, 1)
  assert.equal(w.said.length, 1)
  assert.match(w.said[0] as string, /conflict/)
  assert.doesNotMatch(w.said[0] as string, /ended a life/)
  await w.loop.stop()
})

test('a start that fails tries again after the pause', async () => {
  const w = await world(() => undefined, { before: (b) => { b.g.codes.push(124) } })
  await go(w, 8)
  assert.equal(w.loop.counts.lives, 0)
  assert.match(w.said[0] as string, /could not start a life/)
  assert.equal(await settled(w.loop.done), false)
  pause(w)
  await go(w, 10)
  assert.equal(w.loop.counts.lives, 1)
  assert.equal(w.src.live().length, 2)
  await w.loop.stop()
})

test('expired stops when any slot field 4 names is below it, even by one (derive-loop.7, .8)', async () => {
  const w = await world(() => undefined, { before: (b) => {
    ranTo(b.g, SA0, 6)
    ranTo(b.g, SA1, 5)
  } })
  await go(w, 6)
  // A0 has read to 5 and A1 to 4; the oldest place kept is 5 at both.
  w.src.end(0, { code: EXPIRED, where: null, earliest: [{ slot: SA0, at: { epoch: 0, seq: 5 } }, { slot: SA1, at: { epoch: 0, seq: 5 } }] })
  await go(w, 10)
  assert.equal(w.loop.counts.expired, 1)
  assert.equal(w.loop.counts.lives, 1)
  assert.ok(await settled(w.loop.done))
})

test('an expired end that jumps says so in one line (derive-loop.7)', async () => {
  const w = await world(() => undefined, { before: (b) => { ranTo(b.g, SA0, 6) } })
  await go(w, 6)
  w.src.end(0, { code: EXPIRED, where: null, earliest: [{ slot: SA0, at: { epoch: 0, seq: 5 } }] })
  await go(w, 10)
  assert.equal(w.loop.counts.lives, 2)
  assert.equal(w.said.length, 1)
  assert.match(w.said[0] as string, /no longer keeps records from its place/)
  await w.loop.stop()
})

test('stop() settles while a start waits on a take or a life on a join, and writes nothing after; lag is 0', async () => {
  // The start's barrier waits on a take that does not come.
  const w = await world(() => undefined, { before: (b) => { b.hold.takes = true } })
  await go(w, 8)
  assert.ok(w.g.log.some((x) => x.startsWith('write ')), 'the home row went')
  const stopped = w.loop.stop()
  await go(w, 2)
  assert.ok(await settled(stopped))
  w.hold.takes = false
  await go(w, 8)
  assert.ok(!w.g.log.includes(`write ${claimRow(H)}`), 'no claim after the stop')
  assert.equal(w.loop.counts.lives, 0)
  // The start's home row, which `#groups` does not answer.
  const h = await world(() => undefined, { before: (b) => { b.hold.groups = true } })
  await go(h, 8)
  assert.ok(await settled(h.loop.stop()))
  // A life whose record waits on its join.
  const j = await world((e, x) => { x.t.set([OUT], 1, { from: e }).then(undefined, () => undefined) })
  await go(j, 8)
  j.hold.groups = true
  j.src.commit(0, [set(A0, 1), set(A0, 2)])
  await go(j, 6)
  assert.equal(j.loop.lag, 1)
  const halted = j.loop.stop()
  await go(j, 2)
  assert.ok(await settled(halted))
  assert.equal(j.loop.lag, 0)
  assert.deepEqual(j.src.live(), [])
})

/** What rejected with no handler while `run` went, which ends a live server's process. */
const unhandled = async (run: () => Promise<void>): Promise<unknown[]> => {
  const out: unknown[] = []
  const hear = (e: unknown): void => { out.push(e) }
  process.on('unhandledRejection', hear)
  try {
    await run()
    // Node tells of a rejection once the microtasks are done.
    await new Promise<void>((ok) => { soon(ok) })
  } finally {
    process.off('unhandledRejection', hear)
  }
  return out
}

test('fn that stops its deriver and then rejects leaves no rejection unhandled (derive-loop.9)', async () => {
  const w = await world(async (_e, x) => {
    void x.loop.stop()
    throw new Error('fn threw')
  }, { before: (b) => { b.src.commit(0, [set(A0, 1)]) } })
  assert.deepEqual(await unhandled(() => go(w, 8)), [])
  assert.ok(await settled(w.loop.done))
})

test('no record runs once its life has ended, whichever microtask the end comes in', async () => {
  for (let n = 0; n < 12; n++) {
    let stopped = false
    let after = 0
    const w = await world(() => { if (stopped) after++ })
    await go(w, 8)
    w.src.commit(0, [set(A0, 1), set(A0, 2), set(A0, 3)])
    w.src.serve()
    for (let i = 0; i < n; i++) await Promise.resolve()
    stopped = true
    const done = w.loop.stop()
    await go(w, 2)
    assert.ok(await settled(done))
    assert.equal(after, 0, `stopped ${n} microtasks after the batch`)
  }
})

test('stop() while the home row is under way: its answer comes with the row applied, and no claim follows (2.1)', async () => {
  const w = await world(() => undefined, { before: (b) => { b.hold.groups = true } })
  await go(w, 4)
  assert.ok(await settled(w.loop.stop()))
  // One take brings the row and the answer, as on the server that leads `#groups`.
  w.g.answer()
  w.g.take()
  w.hold.groups = false
  await go(w, 8)
  assert.ok(w.g.log.some((x) => x.startsWith('write home:')), 'the home row was already sent')
  assert.ok(!w.g.log.includes(`write ${claimRow(H)}`), 'nothing is written after the stop')
})

test('fn that stops its deriver and then writes sends nothing: the write is refused (2.1)', async () => {
  const said: unknown[] = []
  const w = await world((e, x) => {
    if (e.value === 2) void x.loop.stop()
    x.t.set([OUT], e.value, { from: e }).then(() => { said.push(e.value) }, () => { said.push('refused') })
  })
  await go(w, 8)
  // Record 1 joins the slot, so record 2's write has nothing to wait for.
  for (const v of [1, 2]) {
    w.src.commit(0, [set(A0, v)])
    await go(w, 8)
  }
  assert.ok(await settled(w.loop.done))
  const sent = w.s.got.map((x) => x.ask.item).filter((i) => i?.kind === 'write' && i.write.change.rows[0] === OUT)
  assert.equal(sent.length, 1, 'the write made after the stop was sent')
  assert.deepEqual(said, [1, 'refused'])
})

test('stop() while the claim is under way: another process of the name wins it, and no home row is written again (2.1)', async () => {
  const w = await world(() => undefined)
  const claims = (): boolean => w.s.got.some((x) => x.ask.item?.kind === 'write' && x.ask.item.write.change.rows[1] === claimRow(H))
  for (let i = 0; i < 20 && !claims(); i++) {
    w.g.answer()
    w.g.take()
    await settle()
    w.s.pump()
  }
  assert.ok(claims(), 'the claim is sent')
  // The other process's claim commits first, and the stop comes before this one's answer.
  w.g.put(partitionOf(TARGET, H), claimRow(H), { name: NAME })
  assert.ok(await settled(w.loop.stop()))
  const at = w.g.log.length
  await go(w, 8)
  const after = w.g.log.slice(at).filter((x) => x.startsWith('write '))
  assert.deepEqual(after, [`write ${claimRow(H)}`], 'nothing but the claim already sent is written after the stop')
})

test('a SUB that throws closes the life\'s SUBs already open before the throw goes on', async () => {
  const { SourceReader } = await import('../reader.ts')
  const closed: number[] = []
  let n = 0
  const feed: Feed = {
    nextSub: () => ++n,
    sub: () => { if (n === 2) throw new Error('no room') },
    close: (sub) => { closed.push(sub) },
  }
  assert.throws(() => new SourceReader({ feed, source: { name: SOURCE, id: SRC, groups: 2 }, cursors: new Map(), queued: () => undefined }), /no room/)
  assert.deepEqual(closed, [1], 'the first SUB is closed, the one that threw is not')
})

// Once each runner made its own streams, so a deriver stopped and started again
// under its name on the same client found its streams' ids held by the first runner's, and every
// life of the second ended there.
test('a deriver stopped, then started again under its name on the same client, takes its streams again', async () => {
  const w = await world((e, x) => { x.t.set([OUT], 1, { from: e }).then(undefined, () => undefined) }, { before: (b) => { b.src.commit(0, [set(A0, 1)]) } })
  await go(w, 10)
  assert.deepEqual(writes(w.s).map(([, n]) => n), [256n])
  assert.ok(await settled(w.loop.stop()))
  w.src.commit(0, [set(A0, 2)])
  const again = start({
    client: w.s.client, target: w.s.client.resource(TARGET, ['a']), groups: w.s.client.resource(GROUPS, ['a']), local: w.g.local,
    source: { name: SOURCE, id: SRC, groups: 2 }, feed: w.src, fn: (e) => { w.t.set([OUT], 2, { from: e }).then(undefined, () => undefined) }, name: NAME,
    print: (_where, e) => { w.printed.push(e) }, say: (line) => { w.said.push(line) },
  })
  await go(w, 12)
  assert.deepEqual(w.said, [], 'no life of the second runner ended')
  assert.equal(again.counts.lives, 1)
  assert.equal(writes(w.s).at(-1)?.[1], 512n, 'record 2 ran, on the stream the first runner made')
  assert.ok(await settled(again.stop()))
})

// ---- The done stream and the fresh read before a stop (the page's 6.5) ----

test('expired: a read below the cut is made again at a fresh point of the target; a done mark there past the cut, it jumps (derive-loop.6, .7)', async () => {
  const runs: string[] = []
  const w = await world((e) => { runs.push(e.version) }, { before: (b) => { ranTo(b.g, SA0, 2) } })
  await go(w, 6)
  // The twin ran records 3 to 6, each write of them answered, and its done mark landed; this
  // server's copy applies it only by the point.
  w.g.points.push(() => {
    w.g.marks.push({ slot: HOME, stream: hid(H, SA0), mark: 6n * 256n + 255n })
    return true
  })
  w.src.end(0, { code: EXPIRED, where: null, earliest: [{ slot: SA0, at: { epoch: 0, seq: 6 } }] })
  await go(w, 10)
  assert.equal(w.g.log.filter((x) => x === 'point').length, 1, 'one fresh point')
  assert.equal(w.loop.counts.expired, 0, 'no stop')
  assert.equal(w.loop.counts.jumps, 1)
  const g0 = w.src.live().find((x) => x.sub.group === 0) as { sub: Sub }
  assert.deepEqual(cursorOf(g0), [[SA0, 6]], 'the done mark\'s record, not the one before it')
  w.src.commit(0, [set(A0, 1), set(A0, 2), set(A0, 3), set(A0, 4), set(A0, 5), set(A0, 6), set(A0, 7)])
  await go(w, 6)
  assert.deepEqual(runs, [versionText(0, 7)], 'record 6 is done: it does not run again')
  await w.loop.stop()
})

test('expired: a fresh point not reached ends the life as a failure: a pause, then a life from the marks, not a stop', async () => {
  const w = await world(() => undefined, { before: (b) => { ranTo(b.g, SA0, 2) } })
  await go(w, 6)
  w.g.points.push(false)
  w.src.end(0, { code: EXPIRED, where: null, earliest: [{ slot: SA0, at: { epoch: 0, seq: 5 } }] })
  await go(w, 10)
  assert.equal(w.loop.counts.expired, 0, 'no stop on a read that may lag')
  assert.match(w.said[w.said.length - 1] as string, /no fresh point of totals/)
  assert.equal(w.loop.counts.lives, 1)
  assert.ok(!(await settled(w.loop.done)), 'still running')
  pause(w)
  await go(w, 10)
  assert.equal(w.loop.counts.lives, 2, 'a life from the marks after the pause')
  await w.loop.stop()
})

test('expired: a fresh point the main thread refuses to ask ends the life as a failure too', async () => {
  const w = await world(() => undefined, { before: (b) => { ranTo(b.g, SA0, 2) } })
  await go(w, 6)
  w.g.points.push(() => { throw new Error('the resource is not open') })
  w.src.end(0, { code: EXPIRED, where: null, earliest: [{ slot: SA0, at: { epoch: 0, seq: 5 } }] })
  await go(w, 10)
  assert.equal(w.loop.counts.expired, 0, 'no stop')
  assert.match(w.said[w.said.length - 1] as string, /no fresh point of totals: the resource is not open/)
  assert.ok(!(await settled(w.loop.done)), 'still running, not ended by a fault')
  pause(w)
  await go(w, 10)
  assert.equal(w.loop.counts.lives, 2, 'a life from the marks after the pause')
  await w.loop.stop()
})

test('expired: stop() while a fresh point is awaited ends the loop at once, with no stop for good', async () => {
  const w = await world(() => undefined, { before: (b) => { ranTo(b.g, SA0, 2) } })
  await go(w, 6)
  w.g.points.push(() => new Promise<boolean>(() => undefined))
  w.src.end(0, { code: EXPIRED, where: null, earliest: [{ slot: SA0, at: { epoch: 0, seq: 5 } }] })
  await go(w, 10)
  assert.equal(w.g.log.filter((x) => x === 'point').length, 1, 'the point is asked')
  assert.ok(!(await settled(w.loop.done)), 'it waits for the point')
  await w.loop.stop()
  assert.ok(await settled(w.loop.done), 'stopped')
  assert.equal(w.loop.counts.expired, 0, 'not a stop for good')
  assert.equal(w.g.log.filter((x) => x === 'marks').length, 2, 'no read after the stop')
})

test('a life\'s done marks go on its done stream once each write is answered, and the next life starts past them', async () => {
  const runs: string[] = []
  const w = await world((e, x) => {
    runs.push(e.version)
    x.t.set([OUT], e.value, { from: e }).then(undefined, () => undefined)
  }, { before: (b) => { b.src.commit(0, [set(A0, 1), set(A0, 2)]) } })
  await go(w, 10)
  // Record 1's at the caught-up pass after record 2, whose write was open then; record 2's at that write's answer.
  assert.deepEqual(bares(w.s, true), [[HOME, 1n * 256n + 255n], [HOME, 2n * 256n + 255n]], 'caught up, each once its writes are answered')
  // A new life: OUT's mark names record 2's write, so the lowest mark alone would run it again.
  w.src.end(0, { code: RETRY, where: null, earliest: null })
  await go(w, 4)
  pause(w)
  await go(w, 10)
  assert.equal(w.loop.counts.lives, 2)
  assert.deepEqual(runs, [versionText(0, 1), versionText(0, 2)], 'record 2 does not run again')
  const g0 = w.src.live().find((x) => x.sub.group === 0) as { sub: Sub }
  assert.deepEqual(cursorOf(g0), [[SA0, 2]])
  await w.loop.stop()
})
