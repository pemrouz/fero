// J-own (server/DESIGN.md 5.3; 2.10): a server's own asks on a scripted line, J-turn's and
// J-open's rows. A handle's write goes through the life's client on the line: the
// open's hints first, as one hand-in, then the write in a later one, each own ask the local
// link 0 and a whole ASK message (E4); its answer comes up as a kind 9 item and resolves it
// (E1). A write in flight at close() is answered `closed`, `refused` before a copy left
// and `unknown` after (open.6). Kind 9 is read strictly, and a life with no client for its own
// writes refuses one.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { fero, type ServerOpened } from '../open.ts'
import { Main } from '../main.ts'
import { ANSWERS, CALL, LEADERSHIP, OPENED } from '../items.ts'
import type { Ctx } from '../../client/src/types.ts'
import type { Own } from './entries.ts'
import { answer, answerItem, aroundMain, callItem, leadership, opened, outcome, take, type Script } from './stub.ts'
import { FeroError } from '../../client/src/error.ts'
import { ASK, ANSWER } from '../../client/src/codec/frame.ts'
import { DONE, NO_LEADER, UNKNOWN } from '../../client/src/codec/code.ts'
import { slotOfStep } from '../../client/src/codec/slot.ts'
import { versionText } from '../../client/src/codec/version.ts'
import { layout, spanned } from '../../client/test/script.ts'

/** The step object with `session.ms` 1,500, as the world's clients have it (no option names it since V5-61). */
const ShortClient = spanned(1_500)

/** A main thread that makes its client, around `fn`. The client holds no lease unless `lease`: the lease's own row holds it. */
const withMain = (fn: (line: Script, m: Main) => Promise<void>, client = true, lease = false, now?: () => number, lineWait = 0): Promise<void> =>
  aroundMain({
    ...(now ? { now } : {}),
    ...(client ? { client: (o) => new ShortClient({ ...o, project: 'shop', lineWait, ...(lease ? {} : { lease: false }) }) } : {}),
  }, fn)

/** A server handle of `orders`, opened and resolved. */
const handle = async (line: Script, m: Main, first = true): Promise<ServerOpened> => {
  const p = fero('orders', { server: true })
  if (first) {
    line.takes.push(take([OPENED, opened(1)]))
    m.turn()
  }
  const h = await p
  assert.ok(!(h instanceof Error) && 'set' in h)
  return h as ServerOpened
}

/** The own asks of the hand-ins since `from` calls, each checked to be local link 0 and an ASK. */
const handed = (line: Script, from: number): Own[] => {
  const own = line.calls.slice(from).flatMap((c) => (c.call === 'handIn' ? c.own : []))
  for (const o of own) assert.deepEqual([o.link, o.verb], [0, ASK], 'each own ask is local link 0, then a whole ASK')
  return own
}

/** A turn that takes kind 9 items answering `asks`: the hints done with a check, writes done at a version. */
const answerAll = (line: Script, m: Main, asks: Own[], code = DONE): void => {
  line.takes.push(take(...asks.map((o): [number, Uint8Array] => {
    const a = o.ask
    const more = a.kind === 'hint' ? { check: layout() } : code === DONE ? { version: { epoch: 0, seq: 1 + a.ask } } : {}
    return [ANSWERS, answerItem(0, answer(a.ask, code, more))]
  })))
  m.turn()
}

/** After a life's first write: the open's two hints go, and are answered; the write goes at the next step's end. */
const ready = (line: Script, m: Main): void => {
  const from = line.calls.length
  m.finish()
  const hints = handed(line, from)
  assert.deepEqual(hints.map((o) => [o.ask.kind, o.ask.check?.name]), [['hint', 'orders'], ['hint', '#sessions']])
  answerAll(line, m, hints)
}

/** Whether the main thread is due for no more than the resend of a copy that left at `at`: a client draws its span from 1 to 2 s. */
const onlyResend = (m: Main, at: number): boolean => { const due = m.due(); return due !== null && due >= at + 1_000 && due <= at + 2_000 }

/** The change type of an own ask's one item, when it is a write. */
const changeType = (o: Own): string | null => (o.ask.item?.kind === 'write' ? o.ask.item.write.change.type : null)

const code = (x: unknown): string => (x instanceof FeroError ? `${x.code} ${x.outcome}` : x instanceof Error ? `error: ${x.message}` : String(x))

test('a handle\'s write counts its timeout from its making, however long ago the last step was, and the server asks for a step then', async () => {
  let t = 1_000
  await withMain(async (line, m) => {
    const h = await handle(line, m)
    void h.set(['p0', 'q'], 1)
    ready(line, m)
    m.finish()
    assert.ok(onlyResend(m, 1_000), 'a write that left has no deadline: it goes again')
    t += 3_000
    const w = h.set(['p0', 'r'], 1, { timeout: 200 })
    m.finish()
    assert.equal(m.due(), 4_200)
    t = 4_199
    m.finish()
    assert.equal(await outcome(w), 'waiting')
    t = 4_200
    m.finish()
    assert.equal(code(await outcome(w)), 'timeout unknown')
    assert.ok(onlyResend(m, 4_000), 'the first write is still out, its second copy left at 4,000')
  }, true, false, () => t)
})

test('a handle\'s write goes down call 1 after the open\'s hints, and its kind 9 answer resolves it (E1, E4)', async () => {
  await withMain(async (line, m) => {
    const h = await handle(line, m)
    const from = line.calls.length
    const w = h.set(['p0', 'r'], 1)
    assert.deepEqual(line.calls.slice(from), [], 'no call before the step\'s end')
    // The first hand-in holds the open's hints alone: the write waits for its layout.
    m.finish()
    const hints = handed(line, from)
    assert.deepEqual(hints.map((o) => o.ask.kind), ['hint', 'hint'])
    answerAll(line, m, hints)
    assert.equal(m.started(), true, 'an answer may settle app code\'s promise')
    const at = line.calls.length
    m.finish()
    const writes = handed(line, at)
    assert.deepEqual(writes.map((o) => [o.ask.kind, o.ask.copy]), [['write', 0]])
    assert.deepEqual(writes.map(changeType), ['update'], 'set is an update write')
    assert.deepEqual(line.calls.slice(at).filter((c) => c.call === 'handIn').length, 1, 'one hand-in a step')
    assert.equal(await outcome(w), 'waiting')
    answerAll(line, m, writes)
    const ack = await outcome(w)
    assert.ok(!(ack instanceof Error) && ack !== 'waiting')
    assert.equal(ack.version, versionText(0, 1 + (writes[0] as Own).ask.ask))
    // A remove goes at the step's end, the layout known.
    const r = h.remove(['p0', 'r'])
    const next = line.calls.length
    m.finish()
    const removes = handed(line, next)
    assert.deepEqual(removes.map((o) => o.ask.kind), ['write'])
    assert.deepEqual(removes.map(changeType), ['remove'], 'remove is a remove write')
    answerAll(line, m, removes)
    assert.ok(!((await outcome(r)) instanceof Error))
    assert.deepEqual(m.counts, { handIns: 3, asks: 4, answers: 4, calls: 0, ends: 0 })
  })
})

test('an own write answered unknown goes again in the next step, with no wait', async () => {
  await withMain(async (line, m) => {
    const h = await handle(line, m)
    const w = h.set(['p0', 'r'], 1)
    ready(line, m)
    const from = line.calls.length
    m.finish()
    const first = handed(line, from)
    answerAll(line, m, first, UNKNOWN)
    const at = line.calls.length
    m.finish()
    const again = handed(line, at)
    assert.deepEqual(again.map((o) => [o.ask.kind, o.ask.copy, o.ask.numbers.number]), [['write', 1, (first[0] as Own).ask.numbers.number]])
    answerAll(line, m, again)
    assert.ok(!((await outcome(w)) instanceof Error))
  })
})

test('an own ask Node never answers goes again at the time the server asks for a step, however quiet it is', async () => {
  let t = 1_000
  await withMain(async (line, m) => {
    const h = await handle(line, m)
    void h.set(['p0', 'r'], 1)
    ready(line, m)
    m.finish()
    t = m.due() ?? 0
    assert.ok(t >= 2_000 && t <= 3_000, 'a resend span after the copy left')
    const at = line.calls.length
    m.finish()
    assert.deepEqual(handed(line, at).map((o) => [o.ask.kind, o.ask.copy]), [['write', 1]])
  }, true, false, () => t)
})

test('an own write refused no-leader waits the line wait; a kind 3 item the turn takes ends it (SHELL 2.8)', async () => {
  let t = 0
  await withMain(async (line, m) => {
    const h = await handle(line, m)
    const w = h.set(['p0', 'r'], 1)
    ready(line, m)
    const from = line.calls.length
    m.finish()
    const [first] = handed(line, from)
    assert.ok(first !== undefined)
    line.takes.push(take([ANSWERS, answerItem(0, answer(first.ask.ask, NO_LEADER, { retryAfter: 5 }))]))
    m.turn()
    t = 10
    const at = line.calls.length
    m.finish()
    assert.deepEqual(handed(line, at), [], 'it waits')
    assert.equal(m.due(), 50, 'Main.due() names the copy that waits')
    // A leader this main thread sees change: the copy goes at the step's end.
    line.takes.push(take([LEADERSHIP, leadership(0, true, 2)]))
    m.turn()
    const next = line.calls.length
    m.finish()
    const again = handed(line, next)
    assert.deepEqual(again.map((o) => [o.ask.kind, o.ask.copy]), [['write', 1]])
    assert.ok(onlyResend(m, 10), 'no wait is left')
    answerAll(line, m, again)
    assert.ok(!((await outcome(w)) instanceof Error))
  }, true, false, () => t, 50)
})

test('a write in flight at close() answers closed: refused before a copy left, unknown after (open.6)', async () => {
  await withMain(async (line, m) => {
    const keep = await handle(line, m)
    const w0 = keep.set(['p3', 'r'], 0)
    ready(line, m)
    const from0 = line.calls.length
    m.finish()
    answerAll(line, m, handed(line, from0))
    assert.ok(!((await outcome(w0)) instanceof Error))
    // Closed in the step that wrote it: no copy left.
    const b = await handle(line, m, false)
    const before = b.set(['p1', 'r'], 1)
    assert.equal(await b.close(), true)
    assert.equal(code(await outcome(before)), 'closed refused')
    // Closed after its copy left.
    const c = await handle(line, m, false)
    const after = c.set(['p2', 'r'], 1)
    const from = line.calls.length
    m.finish()
    assert.deepEqual(handed(line, from).map((o) => o.ask.kind), ['write'])
    assert.equal(await c.close(), true)
    assert.equal(code(await outcome(after)), 'closed unknown')
    // The first handle's writes go on, and the resource stays open while it holds.
    assert.deepEqual(line.calls.filter((x) => x.call === 'close'), [])
    const w = keep.set(['p3', 'r'], 1)
    const at = line.calls.length
    m.finish()
    const own = handed(line, at)
    assert.deepEqual(own.map((o) => o.ask.kind), ['write'], 'the closed write does not go')
    answerAll(line, m, own)
    assert.ok(!((await outcome(w)) instanceof Error))
    assert.equal(code(await outcome(b.set(['p1', 'r'], 2))), 'closed refused')
    assert.equal(await keep.close(), true)
    assert.deepEqual(line.calls.filter((x) => x.call === 'close'), [{ call: 'close', res: 1 }])
  })
})

test('a handler\'s own call takes timeout and retry: told unknown it is asked anew in its run\'s stream, or, with no retry, ends unknown (methods.11, .13)', async () => {
  await withMain(async (line, m) => {
    const calls: PromiseLike<unknown>[] = []
    const p = fero('orders', { server: true, methods: {
      async ask(_: unknown, ctx: Ctx) {
        const at = (ctx.data as unknown as Record<string, { sell(v: unknown, o?: object): PromiseLike<unknown> }>)['p1'] as { sell(v: unknown, o?: object): PromiseLike<unknown> }
        calls.push(at.sell(1, { retry: true, timeout: '3s' }), at.sell(2))
        await Promise.allSettled(calls)
      },
    } })
    line.takes.push(take([LEADERSHIP, leadership(0, true, 1)], [LEADERSHIP, leadership(1, true, 1)], [OPENED, opened(1)]))
    m.turn()
    await p
    line.takes.push(take([CALL, callItem(9, 0, 'ask', null, [])]))
    m.turn()
    ready(line, m)
    const from = line.calls.length
    m.finish()
    const first = handed(line, from)
    assert.deepEqual(first.map((o) => [o.ask.kind, o.ask.numbers.number, o.ask.timeLeft]), [['call', 1, 3_000], ['call', 2, 10_000]])
    answerAll(line, m, first, UNKNOWN)
    assert.equal(code(await outcome(calls[1]!)), 'unknown unknown')
    const at = line.calls.length
    m.finish()
    const again = handed(line, at)
    const [was, now] = [first[0]!.ask, again[0]!.ask]
    assert.deepEqual(again.map((o) => [o.ask.numbers.stream, o.ask.numbers.number, o.ask.numbers.before, o.ask.copy]), [[was.numbers.stream, 3, 0, 0]])
    assert.notEqual(now.callId, was.callId)
    line.takes.push(take([ANSWERS, answerItem(0, answer(now.ask, DONE, { result: { value: 'sold' } }))]))
    m.turn()
    assert.equal(await outcome(calls[0]!), 'sold')
  })
})

test('close() of a handle that is not the last leaves a run\'s own ask in flight, though no other handle has written (open.6)', async () => {
  await withMain(async (line, m) => {
    const row = (g: number): string => { for (let k = 0; ; k++) if ((slotOfStep(`p${k}`) >= 2048 ? 1 : 0) === g) return `p${k}` }
    let w: PromiseLike<unknown> | null = null
    const p = fero('orders', { server: true, methods: {
      async spread(_: unknown, ctx: Ctx) { await (w = (ctx.data as unknown as Record<string, { set(v: unknown): PromiseLike<unknown> }>)[row(1)]!.set(1)) },
    } })
    line.takes.push(take([LEADERSHIP, leadership(0, true, 1)], [OPENED, opened(1)]))
    m.turn()
    // This first handle holds the resource, and never writes.
    await p
    line.takes.push(take([CALL, callItem(9, 0, 'spread', null, [])]))
    m.turn()
    ready(line, m)
    const from = line.calls.length
    m.finish()
    const run = handed(line, from)
    assert.deepEqual(run.map(changeType), ['update'])
    const other = await handle(line, m, false)
    const mine = other.set(['p1', 'r'], 1)
    assert.equal(await other.close(), true)
    assert.equal(code(await outcome(mine)), 'closed refused')
    assert.equal(await outcome(w!), 'waiting', 'the run\'s write is not that handle\'s')
    answerAll(line, m, run)
    assert.ok(!((await outcome(w!)) instanceof Error))
  })
})

test('kind 9 is read strictly, and goes only to a life that made its client', async () => {
  await withMain(async (line, m) => {
    const turn = (t: Uint8Array, why: RegExp): void => {
      line.takes.push(t)
      assert.throws(() => m.turn(), why)
      line.takes.length = 0
    }
    turn(take([ANSWERS, answerItem(0, answer(3, DONE, { version: { epoch: 0, seq: 1 } }))]), /an answer to own ask 3, in a life that made no own ask/)
    const h = await handle(line, m)
    void h.set(['p0', 'r'], 1)
    m.finish()
    turn(take([ANSWERS, answerItem(1, answer(0, DONE, { check: layout() }))]), /an answer on local link 1/)
    turn(take([ANSWERS, answerItem(0, answer(4, DONE, { check: layout() }), 3)]), /ask 3 with an ANSWER to ask 4/)
    const good = answerItem(0, answer(0, DONE, { check: layout() }))
    turn(take([ANSWERS, Uint8Array.from([...good, 0])]), /left in the item/)
    turn(take([ANSWERS, good.subarray(0, 5)]), /no ANSWER message|does not read/)
    // The message's verb: after the link and the ask number.
    const verb = good.slice()
    verb[5] = ASK
    assert.equal(good[5], ANSWER)
    turn(take([ANSWERS, verb]), /not an ANSWER/)
    turn(take([ANSWERS, leadership(0, true, 1)]), /not an ANSWER/)
  })
})

test('with no client from its shell, a server\'s write is refused and makes no call', async () => {
  await withMain(async (line, m) => {
    const h = await handle(line, m)
    const from = line.calls.length
    const w = h.set(['p0', 'r'], 1)
    m.finish()
    assert.match(code(await outcome(w)), /no client for its own writes/)
    assert.equal(m.client(), null)
    assert.deepEqual(line.calls.slice(from), [])
    // A path that is not an array is refused bad-path, as the client's.
    assert.equal(code(await outcome(h.set('p0' as unknown as unknown[], 1))), 'bad-path refused')
  }, false)
})

test('a hand-in Node takes fewer asks of than were handed in is a fault (E4)', async () => {
  await withMain(async (line, m) => {
    await handle(line, m)
    const h = await handle(line, m, false)
    h.set(['p0', 'r'], 1)
    line.short = 1
    assert.throws(() => m.finish(), /Node took 1 entries of the 2 handed in/)
  })
})

test('a life\'s client holds a lease: its register beside the first own write, and Main.due() its next renew', async () => {
  let t = 1_000
  await withMain(async (line, m) => {
    const h = await handle(line, m)
    assert.equal(m.due(), null, 'no client yet, no renew due')
    void h.set(['p0', 'r'], 1)
    ready(line, m)
    const at = line.calls.length
    m.finish()
    const writes = handed(line, at)
    assert.equal(writes.length, 2, 'the lease\'s register and the write')
    assert.ok(writes.every((o) => o.ask.numbers?.stream === (writes[0] as Own).ask.numbers?.stream), 'both in the life\'s session')
    assert.ok(onlyResend(m, 1_000), 'no renew is due while the register is out')
    answerAll(line, m, writes)
    m.finish()
    assert.equal(m.due(), 1_500, 'a renew is due a third of session.ms after the register\'s done')
    t = 1_499
    const before = line.calls.length
    m.finish()
    assert.deepEqual(handed(line, before), [], 'not due yet')
    t = 1_500
    m.finish()
    const renews = handed(line, before)
    assert.equal(renews.length, 1, 'the renew goes at its due time')
    assert.equal(changeType(renews[0] as Own), 'update')
    assert.ok(onlyResend(m, 1_500), 'none is due while it is out')
  }, true, true, () => t)
})
