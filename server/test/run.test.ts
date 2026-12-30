// J-run (server/DESIGN.md 5.3; 2.9): a call's run on a scripted line. A call up (kind 2) runs its
// method's handler in the turn, with ctx.at on its path and ctx.data the root (`methods.2`); its
// writes go down at the step's end as numbered changes of one hand-in, outcome 0 while it runs and
// its end once it has settled: outcome 1 with its value, a FeroError's code with the writes in an
// entry before it, any other throw `threw` with them (`methods.10`). Each write's kind 9 ends its
// handle. A loss, or a later term, ends the run. A write to the other group's row, every write of
// a root call and a method call are own asks, in a stream of the run's own (`stream-numbers.15`),
// and the end waits for them (`writer-judging.10`); a root call's end names group "none".
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { fero } from '../open.ts'
import { Main } from '../main.ts'
import { ANSWERS, CALL, LEADERSHIP } from '../items.ts'
import type { Ctx } from '../run.ts'
import { answer, answerItem, aroundMain, callItem, leadership, outcome, settle, take, type Hand, type Own, type Script } from './stub.ts'
import { Client } from '../../client/src/client.ts'
import { CONFLICT, DONE, FENCED, UNKNOWN } from '../../client/src/codec/code.ts'
import { FeroError, refused } from '../../client/src/error.ts'
import { slotOfStep } from '../../client/src/codec/slot.ts'
import { versionText } from '../../client/src/codec/version.ts'
import { type Ack } from '../../client/src/handle.ts'
import { DEEP } from '../../client/src/key.ts'
import { FIELD_MORE, RECORD_MOST, ROOM_MOST, changeBytes } from '../../client/src/size.ts'
import { putSteps } from '../../client/src/codec/change.ts'
import { Writer } from '../../client/src/codec/num.ts'
import { layout, positionBytes } from '../../client/test/script.ts'
import { type Answer, hasReason } from '../../client/src/codec/answer.ts'
import { op } from '../index.ts'
import { ROOM_OWN } from '../run.ts'
import { P0, P1, answerWrite, brief, call, finish, open, withMain } from './runs.ts'

const code = (x: unknown): string => (x instanceof FeroError ? `${x.code} ${x.outcome}` : x instanceof Error ? `error: ${x.message}` : String(x))

test('a handler sees ctx.at on its path and ctx.data at the root; its write goes in the step\'s hand-in, outcome 1, numbered', async () => {
  await withMain(async (line, m) => {
    const seen: string[] = []
    let w: PromiseLike<Ack> | null = null
    await open(line, m, {
      stamp(v: unknown, ctx: Ctx) {
        seen.push(String(ctx.at), String(ctx.data))
        w = (ctx.at as { set(v: unknown): PromiseLike<Ack> }).set(v)
        return String(ctx.at)
      },
    })
    await call(line, m, 4, 'stamp', 7, P0, ['n'])
    assert.ok(m.started(), 'a call up starts app code')
    assert.deepEqual(seen, [`orders.${P0}.n`, 'orders'])
    const hands = finish(line, m)
    assert.deepEqual(hands.map(brief), [[['ended', `orders.${P0}.n`], [[1, [P0], ['n'], 7]]]])
    const h = hands[0] as Hand
    assert.deepEqual([h.group, h.link, h.ask], [0, 9, 4], 'the hand-in names the call\'s group, link and ask')
    assert.equal(await outcome(w!), 'waiting', 'the write waits for its kind 9')
    await answerWrite(line, m, 4, 1, DONE, 5)
    const ack = await outcome(w!) as Ack
    assert.deepEqual([ack.key, ack.version], [[P0, 'n'], versionText(0, 5)])
    assert.deepEqual([m.counts.calls, m.counts.entries, m.counts.hands], [1, 1, 1])
    assert.deepEqual(finish(line, m), [], 'an ended run hands down nothing more')
  })
})

test('an await on a write yields: its write goes in outcome 0, and what follows its answer in a later hand-in', async () => {
  await withMain(async (line, m) => {
    await open(line, m, {
      async twice(v: number, ctx: Ctx) {
        const at = ctx.at as { set(v: unknown): PromiseLike<Ack> }
        await at.set(v)
        at.set(v + 1)
        return String(ctx.at)
      },
    })
    await call(line, m, 0, 'twice', 3)
    assert.deepEqual(finish(line, m).map(brief), [['goes', [[1, [P0], [], 3]]]])
    assert.deepEqual(finish(line, m), [], 'nothing new: no hand-in')
    await answerWrite(line, m, 0, 1)
    assert.deepEqual(finish(line, m).map(brief), [[['ended', `orders.${P0}`], [[2, [P0], [], 4]]]])
  })
})

test('a throw hands the writes made before it with threw and the message (methods.10)', async () => {
  await withMain(async (line, m) => {
    let w: PromiseLike<Ack> | null = null
    await open(line, m, {
      boom(v: unknown, ctx: Ctx) {
        w = (ctx.at as { set(v: unknown): PromiseLike<Ack> }).set(v)
        throw new Error('boom')
      },
    })
    await call(line, m, 2, 'boom', 1)
    assert.deepEqual(finish(line, m).map(brief), [[['refused', 56, 'boom'], [[1, [P0], [], 1]]]])
    await answerWrite(line, m, 2, 1)
    assert.ok(!(await outcome(w!) instanceof Error), 'the write made before the throw stays, and ends done')
  })
})

test('a thrown value that is not an Error is threw with its text; an async throw is one too', async () => {
  await withMain(async (line, m) => {
    await open(line, m, {
      raw() { throw 42 },
      async later() { await Promise.resolve(); throw new Error('late') },
    })
    await call(line, m, 0, 'raw', null)
    await call(line, m, 1, 'later', null)
    assert.deepEqual(finish(line, m).map(brief), [[['refused', 56, '42'], []], [['refused', 56, 'late'], []]])
  })
})

test('a FeroError\'s code ends the call with no change, the writes waiting in an entry before it', async () => {
  await withMain(async (line, m) => {
    await open(line, m, {
      no(v: unknown, ctx: Ctx) {
        (ctx.at as { set(v: unknown): unknown }).set(v)
        throw refused('conflict', 'orders', { detail: 'taken' })
      },
      bad() { return () => {} },
    })
    await call(line, m, 0, 'no', 1)
    const hands = finish(line, m)
    assert.deepEqual(hands.map(brief), [['goes', [[1, [P0], [], 1]]], [['refused', 50, 'fero: conflict (refused): taken'], []]])
    assert.equal(line.calls.filter((c) => c.call === 'handIn').length, 1, 'both entries in one call 1')
    // A value the codec cannot encode: `unencodable`.
    await call(line, m, 1, 'bad', null)
    const [h] = finish(line, m)
    assert.equal(h?.outcome.kind === 'refused' ? h.outcome.code : -1, 2)
  })
})

test('a handler that lets a write\'s unknown through ends its call threw, the writes made before kept (V5-55, methods.10)', async () => {
  await withMain(async (line, m) => {
    await open(line, m, {
      async pass(_v: unknown, ctx: Ctx) {
        const at = ctx.at as { a: { set(v: unknown): PromiseLike<Ack> }, b: { set(v: unknown): PromiseLike<Ack> } }
        await at.a.set(1).then(undefined, (e: unknown) => { at.b.set(2); throw e })
        return 'never'
      },
    })
    await call(line, m, 0, 'pass', null)
    assert.deepEqual(finish(line, m).map(brief), [['goes', [[1, [P0], ['a'], 1]]]])
    await answerWrite(line, m, 0, 1, UNKNOWN)
    const hands = finish(line, m)
    assert.equal(hands.length, 1, 'one end, with the write made after the answer in it')
    const h = hands[0] as Hand
    assert.equal(h.outcome.kind === 'refused' ? h.outcome.code : -1, 56, 'threw, not unknown: the call ran')
    assert.match(String(h.outcome.kind === 'refused' ? h.outcome.reason : ''), /^fero: unknown \(unknown\)/, 'the unknown error\'s message is the reason')
    assert.deepEqual(h.changes.map((c) => [c.number, c.write.change.path, c.write.change.value]), [[2, ['b'], 2]], 'the write made before the throw stays')
  })
})

test('a kind 9 refusal rejects the write as its code: unknown is unknown, the rest refused', async () => {
  await withMain(async (line, m) => {
    const ws: PromiseLike<Ack>[] = []
    await open(line, m, {
      two(_v: unknown, ctx: Ctx) {
        const at = ctx.at as { a: { set(v: unknown): PromiseLike<Ack> }, b: { set(v: unknown): PromiseLike<Ack> } }
        ws.push(at.a.set(1), at.b.set(2))
        return new Promise(() => {})
      },
    })
    await call(line, m, 0, 'two', null)
    finish(line, m)
    await answerWrite(line, m, 0, 1, CONFLICT)
    await answerWrite(line, m, 0, 2, UNKNOWN)
    assert.deepEqual(await Promise.all(ws.map(async (w) => code(await outcome(w)))), ['conflict refused', 'unknown unknown'])
    line.takes.push(take([ANSWERS, answerItem(9, answer(0, DONE), 0, 3)]))
    assert.throws(() => m.turn(), /answer to write 3 of the call 0 on link 9, which no run of this life holds/)
  })
})

test('a loss, or a gain in a later term, ends the group\'s runs: their writes waiting end unknown as never sent', async () => {
  await withMain(async (line, m) => {
    const ws: PromiseLike<Ack>[] = []
    const hold = (_v: unknown, ctx: Ctx): Promise<void> => {
      ws.push((ctx.at as { set(v: unknown): PromiseLike<Ack> }).set(1))
      return new Promise(() => {})
    }
    await open(line, m, { hold })
    await call(line, m, 0, 'hold', null)
    line.takes.push(take([LEADERSHIP, leadership(0, false, 1)]))
    m.turn()
    assert.equal(code(await outcome(ws[0]!)), 'unknown refused')
    assert.deepEqual(finish(line, m), [], 'nothing of a lost run goes down')
    // A later term: the run of term 2 is ended by the gain of term 3, its handed-in write left
    // for its kind 9.
    line.takes.push(take([LEADERSHIP, leadership(0, true, 2)]))
    m.turn()
    await call(line, m, 1, 'hold', null)
    assert.equal(finish(line, m).length, 1)
    line.takes.push(take([LEADERSHIP, leadership(0, true, 3)]))
    m.turn()
    assert.equal(await outcome(ws[1]!), 'waiting', 'a write handed in waits for its own answer')
    await answerWrite(line, m, 1, 1, UNKNOWN)
    assert.equal(code(await outcome(ws[1]!)), 'unknown unknown')
    // A write made after its run ended never leaves.
    assert.deepEqual(finish(line, m), [])
  })
})

test('a write after its run ended, or with a from, is refused at issue; get and connect are not built in a handler', async () => {
  await withMain(async (line, m) => {
    let late: (() => unknown) | null = null
    const got: string[] = []
    await open(line, m, {
      tries(_v: unknown, ctx: Ctx) {
        const root = ctx.data as Record<string, { set(v: unknown, o?: unknown): PromiseLike<Ack>, get(): PromiseLike<unknown>, connect(): unknown }>
        const mine = root[P0] as { set(v: unknown, o?: unknown): PromiseLike<Ack>, get(): PromiseLike<unknown>, connect(): unknown }
        got.push('from', 'get', 'connect')
        const results = [mine.set(1, { from: {} }), mine.get()]
        try { mine.connect() } catch (e) { got.push(code(e)) }
        late = () => mine.set(2)
        return Promise.all(results.map((r) => outcome(r).then(code)))
      },
    })
    await call(line, m, 0, 'tries', null)
    const hands = finish(line, m)
    assert.deepEqual(hands.map(brief), [[['ended', ['bad-arg refused', 'bad-arg refused']], []]])
    assert.equal(got[3], 'bad-arg refused')
    assert.equal(code(await outcome(late!() as PromiseLike<Ack>)), 'unknown refused')
  })
})

test('left of connect() in a handler, on a server, which serves the resource: an operator on ctx.data is no-such-method, not built yet, and not not-held; a function as its argument, and limit(), are unencodable (line.1, .2; spec/READS.md pick 18)', async () => {
  await withMain(async (line, m) => {
    const got: string[] = []
    await open(line, m, {
      ops(_v: unknown, ctx: Ctx) {
        const root = ctx.data as { filter(a: unknown): unknown, limit(n: number): unknown }
        const ops = [() => root.filter({ n: 1 }), () => root.filter({ by: 'n' }), () => root.filter((x: unknown) => x), () => root.limit(1)]
        for (const op of ops) got.push(code((() => { try { return op() } catch (e) { return e } })()))
        return null
      },
    })
    await call(line, m, 0, 'ops', null)
    assert.deepEqual(finish(line, m).map(brief), [[['ended', null], []]])
    assert.deepEqual(got, ['no-such-method refused', 'no-such-method refused', 'unencodable refused', 'unencodable refused'])
  })
})

test('a handler\'s write wrong in two ways is refused with one code, on a row of the run\'s group and on another\'s: its guard is checked before set(fn), its value before its row\'s slot', async () => {
  await withMain(async (line, m) => {
    await open(line, m, {
      twice(_v: unknown, ctx: Ctx) {
        const root = ctx.data as Record<string, { set(v: unknown, o?: unknown): PromiseLike<Ack> }>
        const both = [P0, P1].map((p) => root[p]!.set(() => 1, { if: { version: 'junk' } }))
        // A lone surrogate has no slot, since it has no UTF-8.
        const deep = [P0, P1, '\ud800'].map((p) => root[p]!.set(op.merge(3 as never)))
        return Promise.all([...both, ...deep].map((r) => outcome(r).then(code)))
      },
    })
    await call(line, m, 7, 'twice', null)
    assert.deepEqual(finish(line, m).map(brief), [[['ended', ['bad-position refused', 'bad-position refused', 'bad-arg refused', 'bad-arg refused', 'bad-arg refused']], []]])
  })
})

test('S1, and A2\'s S1: a handler\'s write takes if: { absent: true } and { present: true } on a row and on a field, as guard kinds 3 and 4 in its hand-in; a false condition stays bad-arg (spec/SURFACE.md 5.5 pick 5, 5.6 pick 12)', async () => {
  await withMain(async (line, m) => {
    const got: string[] = []
    await open(line, m, {
      guards(_v: unknown, ctx: Ctx) {
        type W = { set(v: unknown, o?: unknown): PromiseLike<Ack>, remove(o?: unknown): PromiseLike<Ack> }
        const root = ctx.data as Record<string, W & Record<string, W>>
        const row = root[P0] as W & Record<string, W>
        void row.set(1, { if: { absent: true } })
        void row.remove({ if: { present: true } })
        void row.n!.set(1, { if: { absent: true } })
        void row.n!.remove({ if: { present: true } })
        const refusedHere = [row.set(1, { if: { absent: false } }), row.n!.set(5, { if: { lock: 'x' } })]
        return Promise.all(refusedHere.map((r) => outcome(r).then((x) => { got.push(x instanceof FeroError ? x.hint : String(x)); return code(x) })))
      },
    })
    await call(line, m, 3, 'guards', null)
    const hands = finish(line, m)
    assert.deepEqual(hands.map(brief), [[['ended', ['bad-arg refused', 'bad-arg refused']], [[1, [P0], [], 1], [2, [P0], [], undefined], [3, [P0], ['n'], 1], [4, [P0], ['n'], undefined]]]])
    const h = hands[0] as Hand
    assert.deepEqual(h.changes.map((c) => [c.write.change.type, c.write.guard]),
      [['update', { kind: 'absent' }], ['remove', { kind: 'present' }], ['update', { kind: 'absent' }], ['remove', { kind: 'present' }]])
    assert.match(got[1] as string, /if: \{ lock: \{ name, token \} \}: the other conditions are not built yet/, 'the hint names the ones built')
  })
})

test('S2 (spec/SURFACE.md 5.11): a handler\'s write takes if: { equals: v } on a row and on a field, as guard kind 2 with v in its hand-in, undefined among them; a v the codec refuses is unencodable', async () => {
  await withMain(async (line, m) => {
    await open(line, m, {
      guards(_v: unknown, ctx: Ctx) {
        type W = { set(v: unknown, o?: unknown): PromiseLike<Ack>, remove(o?: unknown): PromiseLike<Ack> }
        const root = ctx.data as Record<string, W & Record<string, W>>
        const row = root[P0] as W & Record<string, W>
        void row.set(1, { if: { equals: { b: [1, 'x'], a: null } } })
        void row.n!.set(5, { if: { equals: 4 } })
        void row.n!.remove({ if: { equals: undefined } })
        return outcome(row.n!.set(6, { if: { equals: () => 4 } })).then(code)
      },
    })
    await call(line, m, 3, 'guards', null)
    const hands = finish(line, m)
    assert.deepEqual(hands.map(brief), [[['ended', 'unencodable refused'], [[1, [P0], [], 1], [2, [P0], ['n'], 5], [3, [P0], ['n'], undefined]]]])
    const h = hands[0] as Hand
    assert.deepEqual(h.changes.map((c) => [c.write.change.type, c.write.guard]),
      [['update', { kind: 'equals', value: { b: [1, 'x'], a: null } }], ['update', { kind: 'equals', value: 4 }], ['remove', { kind: 'equals', value: undefined }]])
  })
})

test('S3 (spec/SURFACE.md 5.16 pick 4): a handler\'s write takes if: { lock: { name, token } } through the same reader, on a row, a field, an op and a batch\'s item, as guard kind 5 in its hand-in; a token that is not one version\'s text is bad-position, any other form bad-arg; a fenced answer rejects with the fence as current', async () => {
  await withMain(async (line, m) => {
    const lock = { name: 'job', token: versionText(0, 3) }
    let fenced: PromiseLike<Ack> | null = null
    await open(line, m, {
      guards(_v: unknown, ctx: Ctx) {
        type W = { set(v: unknown, o?: unknown): PromiseLike<Ack>, remove(o?: unknown): PromiseLike<Ack> }
        const root = ctx.data as Record<string, W & Record<string, W>>
        const row = root[P0] as W & Record<string, W>
        fenced = row.set(1, { if: { lock } })
        void row.n!.remove({ if: { lock } })
        void row.n!.set(op.incr(1), { if: { lock } })
        const refusedHere: PromiseLike<unknown>[] = [row.set(1, { if: { lock: { name: 'job', token: 3 } } }), row.set(1, { if: { lock: { name: 'job' } } }),
          (ctx.batch as Batch)([{ key: [P0, 'a'], value: 1 }, { key: [P0, 'b'], value: 2, if: { lock: { name: 7, token: lock.token } } }])]
        return Promise.all(refusedHere.map((r) => outcome(r).then(code)))
      },
    })
    await call(line, m, 3, 'guards', null)
    const hands = finish(line, m)
    const want = { kind: 'lock', name: 'job', token: { epoch: 0, seq: 3 } }
    assert.deepEqual(hands.map(brief), [[['ended', ['bad-position refused', 'bad-arg refused', 'bad-arg refused']],
      [[1, [P0], [], 1], [2, [P0], ['n'], undefined], [3, [P0], ['n'], 1]]]])
    const h = hands[0] as Hand
    assert.deepEqual(h.changes.map((c) => c.write.guard), [want, want, want])
    assert.deepEqual(h.changes.map((c) => c.write.op ?? null), [null, null, { kind: 'add' }])
    await answerWrite(line, m, 3, 1, FENCED)
    const e = await outcome(fenced!)
    assert.ok(e instanceof FeroError)
    assert.deepEqual([e.code, e.outcome, e.current], ['fenced', 'refused', versionText(0, 1)], 'the fence as current')
  })
})

test('A2\'s S1: a handler\'s ctx.at.stock.set(op.incr(-n, { min: 0 })) goes in its hand-in with the op\'s bytes, and its ack.value is the result (spec/SURFACE.md 5.6 picks 8 and 12)', async () => {
  await withMain(async (line, m) => {
    let w: PromiseLike<Ack> | null = null
    await open(line, m, {
      async sell(n: number, ctx: Ctx) {
        const at = ctx.at as Record<string, { set(v: unknown): PromiseLike<Ack> }>
        w = at.stock!.set(op.incr(-n, { min: 0 }))
        const ack = await w
        return ack.value
      },
    })
    await call(line, m, 6, 'sell', 2)
    const hands = finish(line, m)
    assert.deepEqual(hands.map(brief), [['goes', [[1, [P0], ['stock'], -2]]]])
    const h = hands[0] as Hand
    assert.deepEqual(h.changes.map((c) => c.write.op), [{ kind: 'bounded', min: { value: 0 }, max: null }])
    line.takes.push(take([ANSWERS, answerItem(9, answer(6, DONE, { version: { epoch: 0, seq: 4 }, result: { value: 5 } }), 6, 1)]))
    m.turn()
    await settle()
    const ack = await outcome(w!) as Ack
    assert.deepEqual([ack.key, ack.version, ack.value], [[P0, 'stock'], versionText(0, 4), 5])
    assert.deepEqual(finish(line, m).map(brief), [[['ended', 5], []]], 'the handler returns the result')
  })
})

test('A8\'s W1: a handler\'s write, or batch, whose record could never fit an empty batch is too-large there, and nothing goes down (write-surface.4; spec/SURFACE.md 5.10 pick 1)', async () => {
  await withMain(async (line, m) => {
    const got: unknown[] = []
    await open(line, m, {
      async big(_v: unknown, ctx: Ctx) {
        const at = ctx.at as Record<string, { set(v: unknown): PromiseLike<Ack> }>
        const batch = ctx.batch as Batch
        const half = 'x'.repeat(600_000)
        const all = [at.n!.set('x'.repeat(2 ** 20)), batch([{ key: [P0, 'a'], value: half }, { key: [P0, 'b'], value: half }])]
        for (const p of all) got.push(await Promise.resolve(p).then((v) => v, (e: unknown) => e))
        return 'ok'
      },
    })
    await call(line, m, 7, 'big', null)
    assert.deepEqual(got.map(code), ['too-large refused', 'too-large refused'])
    assert.match((got[0] as FeroError).hint, /a write holds at most 1 MiB/)
    const s = step(line, m)
    assert.deepEqual(s.hands.map(brief), [[['ended', 'ok'], []]], 'nothing but the end goes down')
    assert.deepEqual(s.own.filter((o) => o.ask.kind === 'write'), [])
  })
})

test('5.12\'s W1: a handler\'s merge one byte past the bound the kernel reckons, a record a key, is too-large there, and nothing goes down (write-surface.4; spec/SURFACE.md 5.12, item 2)', async () => {
  // 2,000 keys: 1,999 small ones and a text, sized so that the kernel's `merge_most` is one byte
  // past an empty batch's room.
  const fields = (n: number): Record<string, unknown> => {
    const o: Record<string, unknown> = {}
    for (let i = 1; i < 2000; i++) o[`k${i}`] = i
    o.pad = 'x'.repeat(n)
    return o
  }
  const w = new Writer(32)
  putSteps(w, [P0])
  const most = (n: number): number => RECORD_MOST + changeBytes({ type: 'update', rows: [P0], path: [], at: null, value: fields(n) }) + 2000 * (RECORD_MOST + w.n + FIELD_MORE)
  const n = 1_000_000 - most(1_000_000) + ROOM_MOST + 1
  assert.equal(most(n), ROOM_MOST + 1)
  await withMain(async (line, m) => {
    let got: unknown = null
    await open(line, m, {
      async big(_v: unknown, ctx: Ctx) {
        const at = ctx.at as { set(v: unknown): PromiseLike<Ack> }
        got = await Promise.resolve(at.set(op.merge(fields(n)))).then((v) => v, (e: unknown) => e)
        return 'ok'
      },
    })
    await call(line, m, 7, 'big', null)
    assert.equal(code(got), 'too-large refused')
    const s = step(line, m)
    assert.deepEqual(s.hands.map(brief), [[['ended', 'ok'], []]], 'nothing but the end goes down')
    assert.deepEqual(s.own.filter((o) => o.ask.kind === 'write'), [])
  })
})

test('A2\'s S1: an op a handler gives that A2 does not build is bad-arg there, and nothing goes down', async () => {
  await withMain(async (line, m) => {
    await open(line, m, {
      bad(_v: unknown, ctx: Ctx) {
        const at = ctx.at as Record<string, { set(v: unknown): PromiseLike<Ack> }>
        return Promise.all([at.n!.set(op.push(1)), at.n!.set({ a: op.incr(1) }), at.n!.set(op.max('z'))].map((r) => outcome(r).then(code)))
      },
    })
    await call(line, m, 7, 'bad', null)
    assert.deepEqual(finish(line, m).map(brief), [[['ended', ['bad-arg refused', 'bad-arg refused', 'bad-arg refused']], []]])
  })
})

test('the merges\' S2: a handler\'s ctx.at.set(op.merge(fields)) goes in its hand-in as op kind 5, its fields the change\'s value, and its ack has no value; on a field or as a batch item it is bad-arg there (spec/SURFACE.md 5.9)', async () => {
  await withMain(async (line, m) => {
    let w: PromiseLike<Ack> | null = null
    let bad: Promise<unknown> | null = null
    await open(line, m, {
      async fill(_v: unknown, ctx: Ctx) {
        const at = ctx.at as { set(v: unknown): PromiseLike<Ack> } & Record<string, { set(v: unknown): PromiseLike<Ack> }>
        const many: PromiseLike<unknown>[] = [
          at.n!.set(op.merge({ a: 1 })),
          (ctx.batch as Batch)([{ key: [P0], value: op.merge({ a: 1 }) }, { key: [P0, 'c'], value: 1 }]),
        ]
        bad = Promise.all(many.map((r) => outcome(r).then(code)))
        w = at.set(op.merge({ b: 1, a: 'x' }))
        const ack = await w
        return ack.value === undefined
      },
    })
    await call(line, m, 6, 'fill', null)
    const hands = finish(line, m)
    assert.deepEqual(hands.map(brief), [['goes', [[1, [P0], [], { b: 1, a: 'x' }]]]])
    const h = hands[0] as Hand
    assert.deepEqual(h.changes.map((c) => c.write.op), [{ kind: 'merge' }])
    line.takes.push(take([ANSWERS, answerItem(9, answer(6, DONE, { version: { epoch: 0, seq: 4 } }), 6, 1)]))
    m.turn()
    await settle()
    const ack = await outcome(w!) as Ack
    assert.deepEqual([ack.key, ack.version, ack.value], [[P0], versionText(0, 4), undefined])
    assert.deepEqual(await bad, ['bad-arg refused', 'bad-arg refused'])
    assert.deepEqual(finish(line, m).map(brief), [[['ended', true], []]])
  })
})

test('a method the table does not hold, or a resource opened with none, ends the call no-such-method', async () => {
  await withMain(async (line, m) => {
    await open(line, m, { a() { return 1 } })
    await call(line, m, 0, 'b', null)
    assert.deepEqual(finish(line, m).map(brief), [[['refused', 22, 'b'], []]])
  })
  await withMain(async (line, m) => {
    await open(line, m, undefined)
    await call(line, m, 0, 'a', null)
    assert.deepEqual(finish(line, m).map(brief), [[['refused', 22, 'a'], []]])
  })
})

test('the runs\' entries go before the own asks in one call 1, in the order the runs started', async () => {
  await withMain(async (line, m) => {
    const h = await open(line, m, { one() { return 1 }, two() { return 2 } })
    void h.set([P0, 'x'], 1)
    await call(line, m, 0, 'two', null)
    await call(line, m, 1, 'one', null)
    const from = line.calls.length
    m.finish()
    const call1 = line.calls.slice(from).find((c) => c.call === 'handIn')
    assert.ok(call1 !== undefined && call1.call === 'handIn')
    assert.deepEqual(call1.hands.map((x) => x.ask), [0, 1])
    assert.ok(call1.own.length > 0, 'the own asks after')
  })
})

test('methods is checked at the open: an object of functions, given once a life', async () => {
  await withMain(async (line, m) => {
    const why = async (o: unknown): Promise<string> => code(await outcome(fero('orders', { server: true, methods: o })))
    assert.equal(await why(5), 'config refused')
    assert.equal(await why([() => 1]), 'config refused')
    assert.equal(await why({ a: 1 }), 'config refused')
    await open(line, m, { a() { return 1 } })
    assert.equal(await why({ b() { return 2 } }), 'config refused')
    const again = fero('orders', { server: true })
    assert.ok(!(await outcome(again) instanceof Error), 'an open with no methods joins the first')
  })
})

test('a kind 9 goes to the write it numbers, and one answer ends one write only', async () => {
  await withMain(async (line, m) => {
    const ws: PromiseLike<Ack>[] = []
    await open(line, m, {
      two(_v: unknown, ctx: Ctx) {
        const at = ctx.at as { set(v: unknown): PromiseLike<Ack> }
        ws.push(at.set(1), at.set(2))
        return new Promise(() => {})
      },
    })
    await call(line, m, 0, 'two', null)
    assert.equal(finish(line, m)[0]?.changes.length, 2)
    await answerWrite(line, m, 0, 2, DONE, 7)
    assert.equal(await outcome(ws[0]!), 'waiting', 'write 1 is not the one answered')
    assert.equal(((await outcome(ws[1]!)) as Ack).version, versionText(0, 7))
    // The same number again: the run holds no such write now, though it holds write 1.
    line.takes.push(take([ANSWERS, answerItem(9, answer(0, DONE, { version: { epoch: 0, seq: 8 } }), 0, 2)]))
    assert.throws(() => m.turn(), /answer to write 2 of the call 0 on link 9, which no run of this life holds/)
    assert.equal(await outcome(ws[0]!), 'waiting', 'the refused answer ended nothing')
  })
})

test('a close ends the writes a run handed in: unknown, as their group goes with it', async () => {
  await withMain(async (line, m) => {
    let w: PromiseLike<Ack> | null = null
    const o = await open(line, m, {
      hold(_v: unknown, ctx: Ctx) {
        w = (ctx.at as { set(v: unknown): PromiseLike<Ack> }).set(1)
        return new Promise(() => {})
      },
    })
    await call(line, m, 0, 'hold', null)
    assert.equal(finish(line, m).length, 1)
    assert.equal(await outcome(w!), 'waiting')
    assert.equal(await o.close(), true)
    assert.equal(code(await outcome(w!)), 'unknown unknown')
  })
})

test('a gain in a later term ends a run whose write still waits; a gain in its own term does not', async () => {
  await withMain(async (line, m) => {
    const ws: PromiseLike<Ack>[] = []
    await open(line, m, {
      hold(_v: unknown, ctx: Ctx) {
        ws.push((ctx.at as { set(v: unknown): PromiseLike<Ack> }).set(1))
        return new Promise(() => {})
      },
    })
    await call(line, m, 0, 'hold', null)
    // A gain of the run's own term (a repeat) leaves it alone; its write is still waiting.
    line.takes.push(take([LEADERSHIP, leadership(0, true, 1)]))
    m.turn()
    assert.equal(await outcome(ws[0]!), 'waiting')
    // A gain of a later term ends it, the write waiting never sent.
    line.takes.push(take([LEADERSHIP, leadership(0, true, 2)]))
    m.turn()
    assert.equal(code(await outcome(ws[0]!)), 'unknown refused')
    assert.deepEqual(finish(line, m), [], 'nothing of an ended run goes down')
  })
})

test('a kind 2 for a resource this life closed is passed over, not a call to a resource never opened', async () => {
  await withMain(async (line, m) => {
    const o = await open(line, m, { a() { return 1 } })
    assert.equal(await o.close(), true)
    const calls = m.counts.calls
    line.takes.push(take([CALL, callItem(9, 3, 'a', null, [P0], [])]))
    m.turn()
    await settle()
    assert.equal(m.counts.calls, calls, 'no run starts')
    assert.deepEqual(finish(line, m), [])
  })
  // A resource never opened is still Node's fault.
  await withMain(async (line, m) => {
    line.takes.push(take([CALL, callItem(9, 3, 'a', null, [P0], [])]))
    assert.throws(() => m.turn(), /resource this life has not opened/)
  })
})

/** The step's end: the runs' hand-ins and the own asks made in it. */
const step = (line: Script, m: Main): { hands: Hand[], own: Own[] } => {
  const from = line.calls.length
  m.finish()
  const calls = line.calls.slice(from)
  return { hands: calls.flatMap((c) => (c.call === 'handIn' ? c.hands : [])), own: calls.flatMap((c) => (c.call === 'handIn' ? c.own : [])) }
}

/** A turn that answers own asks: a hint with the layout, a write done at a version, a call done with `result`. */
const answerOwn = async (line: Script, m: Main, asks: Own[], result: unknown = null): Promise<void> => {
  line.takes.push(take(...asks.map((o): [number, Uint8Array] => {
    const a = o.ask
    const more = a.kind === 'hint' ? { check: layout() } : a.kind === 'call' ? { result: { value: result } } : { version: { epoch: 0, seq: 1 + a.ask } }
    return [ANSWERS, answerItem(0, answer(a.ask, DONE, more))]
  })))
  m.turn()
  await settle()
}

/** An own write's row, or null for any other ask. */
const rowOfOwn = (o: Own): unknown => (o.ask.item?.kind === 'write' ? o.ask.item.write.change.rows[0] : null)

test('a write to the other group\'s row is an own ask in the run\'s stream, not the life\'s; the end waits for its answer', async () => {
  await withMain(async (line, m) => {
    let w: PromiseLike<Ack> | null = null
    const h = await open(line, m, {
      spread(v: number, ctx: Ctx) {
        const root = ctx.data as Record<string, { set(v: unknown): PromiseLike<Ack> }>
        void (ctx.at as { set(v: unknown): PromiseLike<Ack> }).set(v)
        w = (root[P1] as { set(v: unknown): PromiseLike<Ack> }).set(v)
        const out = { ended: false }
        w.then(() => { out.ended = true }, () => { out.ended = true })
        return out
      },
    })
    void h.set([P0, 'x'], 1)
    await call(line, m, 0, 'spread', 3)
    // The handler has returned, but its own ask is open: the end waits, its own group's write goes.
    const first = step(line, m)
    assert.deepEqual(first.hands.map(brief), [['goes', [[1, [P0], [], 3]]]])
    assert.deepEqual(first.own.map((o) => o.ask.kind), ['hint', 'hint'])
    await answerOwn(line, m, first.own)
    const second = step(line, m)
    assert.deepEqual(second.hands, [], 'the end still waits')
    assert.deepEqual(second.own.map(rowOfOwn).sort(), [P0, P1].sort())
    const life = second.own.find((o) => rowOfOwn(o) === P0) as Own
    const run = second.own.find((o) => rowOfOwn(o) === P1) as Own
    const session = m.client()?.session.id
    assert.equal(life.ask.numbers.stream, session, 'the life\'s own write is in its session')
    assert.notEqual(run.ask.numbers.stream, session, 'the run\'s write is in a stream of its own')
    assert.ok(run.ask.numbers.stream < 1n << 63n, 'the run stream\'s id has bit 63 clear')
    await answerWrite(line, m, 0, 1)
    assert.deepEqual(step(line, m).hands, [], 'its hand-in\'s write answered, the own ask still open')
    assert.equal(await outcome(w!), 'waiting')
    await answerOwn(line, m, [run])
    assert.ok(!((await outcome(w!)) instanceof Error))
    assert.deepEqual(step(line, m).hands.map(brief), [[['ended', { ended: true }], []]], 'the end goes once its own ask has ended, its value read then')
  })
})

test('the rooms\' S2: a handler\'s room.set on a room of its own group is refused bad-arg at issue, saying it is not built yet, and nothing is sent for it; its row writes after it go in the hand-in; a room\'s assignment throws bad-path there (spec/SURFACE.md 5.9, the client\'s room forms, item 4)', async () => {
  // Only tests hold a resource at depth 2 (spec/SURFACE.md 5.9, the client's room forms, item 3).
  DEEP.add('orders')
  try {
    await withMain(async (line, m) => {
      let w: PromiseLike<Ack> | null = null
      let u: PromiseLike<Ack> | null = null
      let thrown: unknown = null
      await open(line, m, {
        fill(_v: unknown, ctx: Ctx) {
          try {
            (ctx.data as Record<string, unknown>)[P0] = { u1: 1 }
          } catch (e) {
            thrown = e
          }
          // A room write, then a row write in the room. Sent as made, the room write as an own ask
          // and the row write in the hand-in, the row could land first and the room write then
          // remove it.
          const at = ctx.at as { set(v: unknown): PromiseLike<Ack>, u9: { set(v: unknown): PromiseLike<Ack> } }
          w = at.set({ u1: 1 })
          u = at.u9.set(9)
          return null
        },
      })
      await call(line, m, 0, 'fill', null)
      assert.equal(code(thrown), 'bad-path refused')
      const e = await outcome(w!)
      assert.ok(e instanceof FeroError)
      assert.deepEqual([e.code, e.key, e.hint], ['bad-arg', [P0], ROOM_OWN])
      assert.match(e.hint ?? '', /not built yet/)
      const first = step(line, m)
      assert.deepEqual(first.own, [], 'nothing of the room write is sent')
      assert.deepEqual(first.hands.map(brief), [[['ended', null], [[1, [P0, 'u9'], [], 9]]]], 'the row write after it goes in the hand-in')
      await answerWrite(line, m, 0, 1)
      assert.deepEqual((await outcome(u!) as Ack).key, [P0, 'u9'])
    })
  } finally {
    DEEP.delete('orders')
  }
})

test('the rooms\' S2: a handler\'s room.set on a room of the other group is an own ask of a room write in the run\'s stream, and a write to one of its rows after it is the next number in the same stream and slot, so the leader takes them in the order made; the room write\'s Ack comes back with key [room] (spec/SURFACE.md 5.9, item 4)', async () => {
  DEEP.add('orders')
  try {
    await withMain(async (line, m) => {
      let w: PromiseLike<Ack> | null = null
      let u: PromiseLike<Ack> | null = null
      await open(line, m, {
        fill(_v: unknown, ctx: Ctx) {
          const room = (ctx.data as Record<string, { set(v: unknown): PromiseLike<Ack>, u9: { set(v: unknown): PromiseLike<Ack> } }>)[P1]!
          w = room.set({ u1: 1, u2: 'x' })
          u = room.u9.set(9)
          const out = { ended: false }
          Promise.all([w, u]).then(() => { out.ended = true }, () => { out.ended = true })
          return out
        },
      })
      await call(line, m, 0, 'fill', null)
      const first = step(line, m)
      assert.deepEqual(first.hands, [], 'no hand-in: both are own asks, and the end waits for them')
      assert.ok(first.own.length > 0 && first.own.every((o) => o.ask.kind === 'hint'), 'the client asks for its layout first')
      await answerOwn(line, m, first.own)
      const second = step(line, m)
      assert.deepEqual(second.hands, [], 'the end still waits')
      assert.equal(second.own.length, 2)
      const [room, row] = second.own as [Own, Own]
      assert.ok(room.ask.item?.kind === 'write' && row.ask.item?.kind === 'write')
      const rw = room.ask.item.write
      assert.deepEqual([rw.room, rw.change.type, rw.change.rows, rw.change.path, rw.change.value], [true, 'update', [P1], [], { u1: 1, u2: 'x' }])
      assert.deepEqual([row.ask.item.write.room === true, row.ask.item.write.change.rows], [false, [P1, 'u9']])
      // One stream, the run's, and one slot, the room's: the row write's number follows the room
      // write's, so the leader judges it after.
      assert.notEqual(room.ask.numbers.stream, m.client()?.session.id, 'the run\'s room write is in a stream of its own')
      assert.equal(row.ask.numbers.stream, room.ask.numbers.stream)
      assert.equal(slotOfStep(P1), slotOfStep(rowOfOwn(row) as string))
      assert.equal(Number(row.ask.numbers.number), Number(room.ask.numbers.number) + 1)
      assert.equal(await outcome(w!), 'waiting')
      await answerOwn(line, m, [room, row])
      const ack = await outcome(w!) as Ack
      assert.deepEqual([ack.key, ack.version, ack.value], [[P1], versionText(0, 1 + room.ask.ask), undefined])
      assert.deepEqual((await outcome(u!) as Ack).key, [P1, 'u9'])
      assert.deepEqual(step(line, m).hands.map(brief), [[['ended', { ended: true }], []]])
    })
  } finally {
    DEEP.delete('orders')
  }
})

test('a method call from a handler is an own ask in the run\'s stream, and its value is the handler\'s', async () => {
  await withMain(async (line, m) => {
    await open(line, m, {
      chain(v: unknown, ctx: Ctx) { return (ctx.at as { relay(v: unknown): PromiseLike<unknown> }).relay(v) },
    })
    await call(line, m, 0, 'chain', 5, P0, ['n'])
    const first = step(line, m)
    assert.deepEqual(first.hands, [], 'nothing to hand down while its call is out')
    assert.deepEqual(first.own.map((o) => o.ask.kind), ['hint', 'hint'])
    await answerOwn(line, m, first.own)
    const { hands, own } = step(line, m)
    assert.deepEqual(hands, [])
    assert.deepEqual(own.map((o) => [o.ask.kind, o.ask.call?.method, o.ask.call?.arg, o.ask.rows, o.ask.path]), [['call', 'relay', 5, [P0], ['n']]])
    assert.notEqual((own[0] as Own).ask.numbers.stream, m.client()?.session.id)
    await answerOwn(line, m, own, `orders.${P0}.n`)
    assert.deepEqual(step(line, m).hands.map(brief), [[['ended', `orders.${P0}.n`], []]])
  })
})

test('a method call from a handler with { once } or a wrong option is refused bad-arg at issue and never sent (2.11; METHODS pick 4)', async () => {
  await withMain(async (line, m) => {
    const hints: string[] = []
    await open(line, m, {
      twice(v: unknown, ctx: Ctx) {
        type C = (v: unknown, o?: unknown) => PromiseLike<unknown>
        const at = ctx.at as { relay: C }
        const root = ctx.data as { ping: C }
        // The same once name twice: before, both went out and the callee ran twice.
        const made = [at.relay(v, { once: 'order-981' }), at.relay(v, { once: 'order-981' }), root.ping(v, { once: 'order-981' }), at.relay(v, { retry: 'yes' })]
        return Promise.all(made.map((r) => outcome(r).then((x) => { hints.push(x instanceof FeroError ? x.hint : String(x)); return code(x) })))
      },
    })
    await call(line, m, 0, 'twice', 5, P0, ['n'])
    let own: Own[] = []
    let hands: Hand[] = []
    for (let i = 0; i < 3 && hands.length === 0; i++) {
      const s = step(line, m)
      own = own.concat(s.own)
      hands = s.hands
      if (s.own.length > 0) await answerOwn(line, m, s.own)
    }
    assert.deepEqual(own.filter((o) => o.ask.kind === 'call'), [], 'no call sent')
    assert.deepEqual(hands.map(brief), [[['ended', ['bad-arg refused', 'bad-arg refused', 'bad-arg refused', 'bad-arg refused']], []]])
    assert.deepEqual(hints.map((h) => /^Leave once out of the call: it is not built yet\.$/.test(h)), [true, true, true, false])
    assert.equal(hints[3], 'Pass retry: true, or leave it out.')
  })
})

test('a method call from a handler takes timeout and retry, and goes as one own ask (METHODS pick 4)', async () => {
  await withMain(async (line, m) => {
    await open(line, m, {
      twice(v: unknown, ctx: Ctx) {
        return (ctx.at as { relay(v: unknown, o: unknown): PromiseLike<unknown> }).relay(v, { timeout: '5s', retry: true })
      },
    })
    await call(line, m, 0, 'twice', 5, P0, ['n'])
    let own: Own[] = []
    let hands: Hand[] = []
    for (let i = 0; i < 4 && hands.length === 0; i++) {
      const s = step(line, m)
      own = own.concat(s.own)
      hands = s.hands
      if (s.own.length > 0) await answerOwn(line, m, s.own, 'back')
    }
    assert.equal(own.filter((o) => o.ask.kind === 'call').length, 1, 'one call sent')
    assert.deepEqual(hands.map(brief), [[['ended', 'back'], []]])
  })
})

test('a nested call the handler fires and does not await holds the run\'s end until it has ended (writer-judging.10)', async () => {
  await withMain(async (line, m) => {
    await open(line, m, {
      fire(v: unknown, ctx: Ctx) {
        void (ctx.at as { relay(v: unknown): PromiseLike<unknown> }).relay(v)
        return 'done'
      },
    })
    await call(line, m, 0, 'fire', 5, P0, ['n'])
    const first = step(line, m)
    assert.deepEqual(first.hands, [], 'the handler has returned, but its call is out: no end yet')
    await answerOwn(line, m, first.own)
    const { hands, own } = step(line, m)
    assert.deepEqual(hands, [], 'still no end while the call is open')
    assert.deepEqual(own.map((o) => o.ask.kind), ['call'])
    await answerOwn(line, m, own, 'x')
    assert.deepEqual(step(line, m).hands.map(brief), [[['ended', 'done'], []]], 'the end goes once the call has ended')
  })
})

test('a root call runs with no group: each write an own ask, one stream a run, no loss ends it, its end of group "none"', async () => {
  await withMain(async (line, m) => {
    const seen: string[] = []
    const ws: PromiseLike<Ack>[] = []
    await open(line, m, {
      fan(v: number, ctx: Ctx) {
        seen.push(String(ctx.at), String(ctx.data))
        const root = ctx.data as Record<string, { set(v: unknown): PromiseLike<Ack> }>
        ws.push((root[P0] as { set(v: unknown): PromiseLike<Ack> }).set(v), (root[P1] as { set(v: unknown): PromiseLike<Ack> }).set(v))
        return v * 2
      },
    })
    line.takes.push(take([CALL, callItem(9, 2, 'fan', 4, [], [])]))
    m.turn()
    await settle()
    assert.deepEqual(seen, ['orders', 'orders'], 'ctx.at is the root')
    const first = step(line, m)
    assert.deepEqual(first.hands, [], 'a root call hands down no write')
    assert.deepEqual(first.own.map((o) => o.ask.kind), ['hint', 'hint'])
    await answerOwn(line, m, first.own)
    const { hands, own } = step(line, m)
    assert.deepEqual(hands, [])
    assert.deepEqual(own.map(rowOfOwn), [P0, P1])
    const stream = (own[0] as Own).ask.numbers.stream
    assert.equal((own[1] as Own).ask.numbers.stream, stream, 'one stream a run')
    assert.notEqual(stream, m.client()?.session.id)
    // A loss of a group ends no root call's run.
    line.takes.push(take([LEADERSHIP, leadership(0, false, 1)]))
    m.turn()
    assert.equal(await outcome(ws[0]!), 'waiting')
    await answerOwn(line, m, own)
    const ended = step(line, m).hands
    assert.deepEqual(ended.map(brief), [[['ended', 8], []]])
    const e = ended[0] as Hand
    assert.deepEqual([[...e.resource], e.group, e.link, e.ask], [Array(16).fill(0), 0, 9, 2], 'group "none": 18 zero bytes, then the call\'s link and ask')
    // Another root call: a stream of its own.
    line.takes.push(take([CALL, callItem(9, 3, 'fan', 1, [], [])]))
    m.turn()
    await settle()
    const next = step(line, m).own
    assert.deepEqual(next.map(rowOfOwn), [P0, P1])
    assert.notEqual((next[0] as Own).ask.numbers.stream, stream, 'each run its own stream')
  })
})

/**
 * Node's answer to the caller of a run that ended as `h` did (2.9, "In Node", item 7, kept by
 * V5-61): the end's value, or its code with its reason as field 9 only where the code has that
 * field (`rule`, `invalid`, `schema`, `threw`), a text else an empty text.
 */
const answerOf = (ask: number, h: Hand): Answer => {
  const o = h.outcome
  if (o.kind === 'ended') return answer(ask, DONE, { result: { value: o.value } })
  if (o.kind !== 'refused') throw new Error('answerOf: a hand-in that does not end its run')
  return answer(ask, o.code, hasReason(o.code) ? { reason: typeof o.reason === 'string' ? o.reason : '' } : {})
}

/**
 * `chain` awaits a nested `relay`, which awaits a nested `stamp`, each a run on this one line: the
 * test plays Node between them, taking each own call up as a kind 2 and answering it from its
 * callee's end as `answerOf` does. `stampAnswer` answers `relay`'s call of `stamp` in place of
 * `stamp`'s own end, when given. Gives each run's end, `stamp`'s (or null), `relay`'s, `chain`'s.
 */
const nested = async (stamp: (v: unknown, ctx: Ctx) => unknown, stampAnswer: ((ask: number) => Answer) | null): Promise<(Hand | null)[]> => {
  let ends: (Hand | null)[] = []
  await withMain(async (line, m) => {
    type At = { relay(v: unknown): PromiseLike<unknown>, stamp(v: unknown): PromiseLike<unknown> }
    await open(line, m, {
      chain: async (v: unknown, ctx: Ctx) => await (ctx.at as At).relay(v),
      relay: async (v: unknown, ctx: Ctx) => await (ctx.at as At).stamp(v),
      stamp,
    })
    const one = (s: { hands: Hand[] }): Hand => {
      assert.equal(s.hands.length, 1, 'one end in the step')
      return s.hands[0] as Hand
    }
    const callOf = (s: { own: Own[] }, method: string): Own => {
      const o = s.own.find((x) => x.ask.kind === 'call')
      assert.equal(o?.ask.call?.method, method, `an own call of ${method}`)
      return o as Own
    }
    await call(line, m, 0, 'chain', 5)
    await answerOwn(line, m, step(line, m).own)
    const relayCall = callOf(step(line, m), 'relay')
    await call(line, m, 1, 'relay', 5)
    const stampCall = callOf(step(line, m), 'stamp')
    let stampEnd: Hand | null = null
    let toRelay: Answer
    if (stampAnswer === null) {
      await call(line, m, 2, 'stamp', 5)
      stampEnd = one(step(line, m))
      toRelay = answerOf(stampCall.ask.ask, stampEnd)
    } else toRelay = stampAnswer(stampCall.ask.ask)
    line.takes.push(take([ANSWERS, answerItem(0, toRelay)]))
    m.turn()
    await settle()
    const relayEnd = one(step(line, m))
    line.takes.push(take([ANSWERS, answerItem(0, answerOf(relayCall.ask.ask, relayEnd))]))
    m.turn()
    await settle()
    ends = [stampEnd, relayEnd, one(step(line, m))]
  })
  return ends
}

/** A run's end, short: its outcome's code and reason. */
const endOf = (h: Hand | null): unknown => (h === null ? null : h.outcome.kind === 'refused' ? [h.outcome.code, h.outcome.reason] : h.outcome)

test('a handler that lets a nested call\'s refusal through ends with the callee\'s reason, two levels up; a code with no reason on the wire carries none (methods.10)', async () => {
  // `stamp` throws `odd`: `threw` carries its reason on the wire, so `relay` and `chain` end with it.
  assert.deepEqual((await nested(() => { throw new Error('odd') }, null)).map(endOf), [[56, 'odd'], [56, 'odd'], [56, 'odd']])
  // `relay`'s `stamp` answered `unknown`, which carries no reason: `relay` ends `threw` with that
  // error's message (V5-55), and `chain` with `relay`'s reason, which `threw` carries.
  const lost = (await nested(() => 'never run', (ask) => answer(ask, UNKNOWN))).map(endOf)
  assert.equal(lost[0], null)
  assert.match(String((lost[1] as unknown[])[1]), /^fero: unknown \(unknown\)/)
  assert.deepEqual(lost[2], lost[1], 'chain ends with relay\'s reason')
  // `stamp` lets its `get()`'s `bad-arg` through: the code reaches each caller as itself, but its
  // reason has no field on the wire, so no caller learns it (an open point: server/DESIGN.md 7.2).
  const bad = (await nested(async (_v: unknown, ctx: Ctx) => await (ctx.at as { get(): PromiseLike<unknown> }).get(), null)).map(endOf)
  assert.deepEqual(bad[0], [7, 'fero: bad-arg (refused): get() in a handler'])
  assert.deepEqual(bad.slice(1), [[7, 'fero: bad-arg (refused)'], [7, 'fero: bad-arg (refused)']], 'the code as itself; its words lost at the wire')
})

test('a handler that lets a nested call\'s rule, invalid or schema refusal through ends with that code and its reason (methods.10)', async () => {
  // These codes are the run's own: the reason goes up as the error holds it, not as its message.
  for (const code of [52, 19, 18]) {
    const ends = (await nested(() => 'never run', (ask) => answer(ask, code, { reason: 'no good' }))).map(endOf)
    assert.deepEqual(ends.slice(1), [[code, 'no good'], [code, 'no good']], `code ${code}`)
  }
})

test('a handler that lets a nested call\'s empty reason through keeps it empty one level up (methods.10)', async () => {
  const ends = (await nested(() => { throw new Error('') }, null)).map(endOf)
  assert.deepEqual(ends, [[56, ''], [56, ''], [56, '']])
})

// ---- A2's S1 for batches (spec/SURFACE.md 5.8 picks 7, 8, 10 and 11) ----

/** A handler's ctx.batch, as app code calls it. */
type Batch = (writes: readonly unknown[], opts?: unknown) => PromiseLike<Ack[]>

/** A turn that takes a kind 9 item for change `number` of the call `ask` on link 9, with `more` on its answer. */
const answerChange = async (line: Script, m: Main, ask: number, number: number, c: number, more: Partial<Answer>): Promise<void> => {
  line.takes.push(take([ANSWERS, answerItem(9, answer(ask, c, more), ask, number)]))
  m.turn()
  await settle()
}

test('A2\'s S1: ctx.batch goes down in a hand-in of its own, taken whole with 0 checks, after the hand-in of the writes before it; its Ack[] from the kind 9 items (5.8 picks 7, 8 and 11; writer-judging.6)', async () => {
  await withMain(async (line, m) => {
    let b: PromiseLike<Ack[]> | null = null
    await open(line, m, {
      bulk(v: number, ctx: Ctx) {
        const at = ctx.at as Record<string, { set(v: unknown): PromiseLike<Ack> }>
        void (ctx.at as { set(v: unknown): PromiseLike<Ack> }).set(v)
        b = (ctx.batch as Batch)([{ key: [P0, 'a'], value: 1 }, { key: [P0, 'n'], value: op.incr(2) }])
        void at.z!.set(3)
        return 'ok'
      },
    })
    await call(line, m, 5, 'bulk', 7)
    const hands = finish(line, m)
    assert.deepEqual(hands.map(brief), [
      ['goes', [[1, [P0], [], 7]]],
      ['goes', [[2, [P0], ['a'], 1], [3, [P0], ['n'], 2]]],
      [['ended', 'ok'], [[4, [P0], ['z'], 3]]],
    ], 'the write before the batch first, then the batch alone, then the end with the write after it')
    assert.deepEqual(hands.map((h) => h.whole), [false, true, false], 'only the batch\'s hand-in is taken whole')
    assert.deepEqual((hands[1] as Hand).changes.map((c) => c.write.op?.kind), [undefined, 'add'])
    await answerChange(line, m, 5, 2, DONE, { version: { epoch: 0, seq: 6 } })
    assert.equal(await outcome(b!), 'waiting', 'the batch waits for each change\'s answer')
    await answerChange(line, m, 5, 3, DONE, { version: { epoch: 0, seq: 7 }, result: { value: 9 } })
    const acks = await outcome(b!) as Ack[]
    assert.deepEqual(acks.map((a) => [a.key, a.version, a.value]), [[[P0, 'a'], versionText(0, 6), undefined], [[P0, 'n'], versionText(0, 7), 9]])
  })
})

test('A2\'s S1: one change of a whole hand-in refused rejects the batch with that item\'s key, and the run waits for no other change\'s answer, since the kernel answers only the refused one (5.8 picks 8 and 11)', async () => {
  await withMain(async (line, m) => {
    let b: PromiseLike<Ack[]> | null = null
    await open(line, m, {
      bulk(_v: number, ctx: Ctx) {
        b = (ctx.batch as Batch)([{ key: [P0, 'a'], value: 1 }, { key: [P0, 'b'], value: 2, if: { present: true } }, { key: [P0, 'c'], value: 3 }])
        return 'ok'
      },
    })
    await call(line, m, 6, 'bulk', 0)
    const hands = finish(line, m)
    assert.deepEqual(hands.map((h) => [brief(h), h.whole]), [
      [['goes', [[1, [P0], ['a'], 1], [2, [P0], ['b'], 2], [3, [P0], ['c'], 3]]], true],
      [[['ended', 'ok'], []], false],
    ])
    await answerChange(line, m, 6, 2, CONFLICT, { current: { epoch: 0, seq: 4 } })
    const e = await outcome(b!)
    assert.ok(e instanceof FeroError)
    assert.deepEqual([e.code, e.outcome, e.key, e.current], ['conflict', 'refused', [P0, 'b'], versionText(0, 4)])
    // The kernel answers no other change of a refused whole hand-in: the run holds none waiting,
    // so it is over, and an answer to another of its changes is one no run holds. (An `unknown`
    // is not so: the rows below.)
    line.takes.push(take([ANSWERS, answerItem(9, answer(6, DONE, { version: { epoch: 0, seq: 5 } }), 6, 3)]))
    assert.throws(() => m.turn(), /which no run of this life holds/)
  })
})

// The kernel answers EACH change of a whole hand-in it took `unknown` when it drops the batch that
// holds it, loses its group, or finds the hand-in late (B7 in crates/kernel/tests/hand.rs), all in
// one of its steps, so in one turn here. A run that let go of the batch's other changes at the
// first `unknown` would stop the life at the second, an answer no run holds.

/** Three changes of one batch, as a handler's ctx.batch makes them on P0. */
const three = (ctx: Ctx): PromiseLike<Ack[]> =>
  (ctx.batch as Batch)([{ key: [P0, 'a'], value: 1 }, { key: [P0, 'b'], value: op.incr(1) }, { key: [P0, 'c'], remove: true }])

/** A kind 9 item `unknown` for change `number` of the call `ask` on link 9. */
const unknownOf = (ask: number, number: number): [number, Uint8Array] => [ANSWERS, answerItem(9, answer(ask, UNKNOWN), ask, number)]

test('S1 (spec/SURFACE.md 5.8): a whole hand-in\'s batch dropped before its commit, each change answered unknown in one turn, rejects unknown with no key, and the run takes every answer and then ends (writer-judging.11)', async () => {
  await withMain(async (line, m) => {
    let b: PromiseLike<Ack[]> | null = null
    await open(line, m, { bulk(_v: number, ctx: Ctx) { b = three(ctx); return 'ok' } })
    await call(line, m, 6, 'bulk', 0)
    assert.deepEqual(finish(line, m).map((h) => h.whole), [true, false], 'the batch, then the end')
    line.takes.push(take(unknownOf(6, 1), unknownOf(6, 2), unknownOf(6, 3)))
    m.turn()
    const e = await outcome(b!)
    assert.ok(e instanceof FeroError)
    assert.deepEqual([e.code, e.outcome, e.key], ['unknown', 'unknown', undefined], 'no item is to blame')
    assert.deepEqual(finish(line, m), [])
    // The run owes nothing more, so it is gone.
    line.takes.push(take(unknownOf(6, 3)))
    assert.throws(() => m.turn(), /answer to write 3 of the call 6 on link 9, which no run of this life holds/)
  })
})

test('S1 (spec/SURFACE.md 5.8): a loss of the group, then each change of the batch it held answered unknown, in the order Node gathers them, ends the batch once (writer-judging.11)', async () => {
  await withMain(async (line, m) => {
    let b: PromiseLike<Ack[]> | null = null
    await open(line, m, { bulk(_v: number, ctx: Ctx) { b = three(ctx); return new Promise(() => {}) } })
    await call(line, m, 6, 'bulk', 0)
    assert.deepEqual(finish(line, m).map((h) => h.whole), [true])
    // A take gives the leadership events first, then the answers (Node's gather, pick 16).
    line.takes.push(take([LEADERSHIP, leadership(0, false, 1)], unknownOf(6, 1), unknownOf(6, 2), unknownOf(6, 3)))
    m.turn()
    assert.equal(code(await outcome(b!)), 'unknown unknown')
    assert.deepEqual(finish(line, m), [], 'a lost run hands nothing down')
    line.takes.push(take(unknownOf(6, 2)))
    assert.throws(() => m.turn(), /which no run of this life holds/)
  })
})

test('S1 (spec/SURFACE.md 5.8): a whole hand-in that came late, each change answered unknown at once, rejects the batch while the handler runs on, and the handler\'s end still goes down (stream-numbers.13)', async () => {
  await withMain(async (line, m) => {
    const got: string[] = []
    await open(line, m, {
      async bulk(_v: number, ctx: Ctx) {
        got.push(code(await Promise.resolve(three(ctx)).then(() => 'done', (e: unknown) => e)))
        return 'after'
      },
    })
    await call(line, m, 6, 'bulk', 0)
    assert.deepEqual(finish(line, m).map((h) => h.whole), [true])
    line.takes.push(take(unknownOf(6, 1)), take(unknownOf(6, 2), unknownOf(6, 3)))
    m.turn()
    await settle()
    assert.deepEqual(got, ['unknown unknown'])
    assert.deepEqual(finish(line, m).map(brief), [[['ended', 'after'], []]])
  })
})

test('S1 (spec/SURFACE.md 5.8): a refused change put back whose refusal went unknown is the only change answered, first or not; the run owes no other past the step\'s end', async () => {
  for (const at of [1, 2]) {
    await withMain(async (line, m) => {
      let b: PromiseLike<Ack[]> | null = null
      await open(line, m, { bulk(_v: number, ctx: Ctx) { b = three(ctx); return 'ok' } })
      await call(line, m, 6, 'bulk', 0)
      finish(line, m)
      line.takes.push(take(unknownOf(6, at)))
      m.turn()
      assert.equal(code(await outcome(b!)), 'unknown unknown', `change ${at}`)
      assert.deepEqual(finish(line, m), [])
      line.takes.push(take(unknownOf(6, 3)))
      assert.throws(() => m.turn(), /which no run of this life holds/, `change ${at}: the run ended at the step's end`)
    })
  }
})

test('A2\'s S1: on the root, or on the other group\'s rows, ctx.batch is one own ask of count n in the run\'s stream, its Acks from the answer\'s list (5.8 pick 11)', async () => {
  await withMain(async (line, m) => {
    const bs: PromiseLike<Ack[]>[] = []
    await open(line, m, {
      bulk(_v: number, ctx: Ctx) {
        bs.push((ctx.batch as Batch)([{ key: [P1, 'a'], value: 1 }, { key: [P1, 'b'], remove: true }]))
        return 'ok'
      },
    })
    for (const [ask, row] of [[2, []], [3, [P0]]] as const) {
      line.takes.push(take([CALL, callItem(9, ask, 'bulk', 0, [...row], [])]))
      m.turn()
      await settle()
    }
    const first = step(line, m)
    assert.deepEqual(first.hands.map(brief), [], 'no write of the batches goes in a hand-in')
    await answerOwn(line, m, first.own.filter((o) => o.ask.kind === 'hint'))
    const writes = step(line, m).own.filter((o) => o.ask.kind === 'write')
    assert.equal(writes.length, 2, 'one ask a batch')
    for (const o of writes) {
      assert.deepEqual([o.ask.item, ...(o.ask.more ?? [])].map((i) => (i?.kind === 'write' ? [i.write.change.type, i.write.change.path] : null)), [['update', ['a']], ['remove', ['b']]])
      assert.notEqual(o.ask.numbers.stream, m.client()?.session.id, 'in the run\'s own stream')
    }
    line.takes.push(take(...writes.map((o): [number, Uint8Array] => [ANSWERS, answerItem(0, answer(o.ask.ask, DONE, {
      version: { epoch: 0, seq: 9 }, result: { value: [[positionBytes(0, 8)], [positionBytes(0, 9)]] },
    }))])))
    m.turn()
    await settle()
    for (const b of bs) {
      const acks = await outcome(b) as Ack[]
      assert.deepEqual(acks.map((a) => [a.key, a.version]), [[[P1, 'a'], versionText(0, 8)], [[P1, 'b'], versionText(0, 9)]])
    }
  })
})

test('A2\'s S1 and C2: in a handler, a batch is checked as a client\'s, and a field write\'s or a field item\'s ttl or while is field-ttl, a row\'s or a row item\'s while bad-arg in either group; nothing goes down (5.8 picks 9 and 10, 5.17 pick 1; field-records.2)', async () => {
  await withMain(async (line, m) => {
    const got: unknown[] = []
    await open(line, m, {
      async bad(_v: number, ctx: Ctx) {
        const at = ctx.at as Record<string, { set(v: unknown, o?: unknown): PromiseLike<Ack> }>
        const batch = ctx.batch as Batch
        const all = [
          at.a!.set(1, { ttl: 5 }),
          at.a!.set(1, { while: 'session' }),
          batch([{ key: [P0], value: 1 }, { key: [P0, 'a'], value: 2, ttl: 5 }]),
          batch([{ key: [P0, 'a'], value: 1 }, { key: [P1, 'a'], value: 2 }]),
          batch([{ key: [P0, 'a'], value: 1 }, { key: [P0, 'b'], value: 2 }], { from: {} }),
          batch([{ key: [P0, 'a'] }]),
          batch([]), ...[P0, P1].flatMap((p) => [(ctx.data as typeof at)[p]!.set(1, { while: 'session' }), batch([{ key: [p], value: 1, while: 'session' }, { key: [p, 'b'], value: 2 }])]),
        ]
        for (const p of all) got.push(await Promise.resolve(p).then((v) => v, (e: unknown) => e))
        return 'ok'
      },
    })
    await call(line, m, 7, 'bad', 0)
    assert.deepEqual(got.map((x) => (Array.isArray(x) ? x : code(x))), [
      'field-ttl refused', 'field-ttl refused', 'field-ttl refused', 'cross-partition refused', 'bad-arg refused', 'bad-arg refused', [], ...Array(4).fill('bad-arg refused'),
    ])
    assert.deepEqual([(got[2] as FeroError).key, got.slice(7).every((e) => /a handler's writes ride no session with a lease/.test((e as FeroError).hint))], [[P0, 'a'], true])
    const s = step(line, m)
    assert.deepEqual(s.hands.map(brief), [[['ended', 'ok'], []]], 'nothing but the end goes down')
    assert.deepEqual(s.own.filter((o) => o.ask.kind === 'write'), [])
  })
})

test('C5 (spec/SURFACE.md 5.13 pick 12): a handler\'s set and batch item take a ttl and an expired guard, which go down in its hand-in; its touch is bad-arg there (7.2 item 28), and a remove\'s, a merge\'s or a bad ttl is refused', async () => {
  await withMain(async (line, m) => {
    const got: string[] = []
    await open(line, m, {
      ttl(_v: unknown, ctx: Ctx) {
        type W = { set(v: unknown, o?: unknown): PromiseLike<Ack>, remove(o?: unknown): PromiseLike<Ack>, touch(o?: unknown): PromiseLike<Ack> }
        const root = ctx.data as Record<string, W & Record<string, W>>
        const row = root[P0] as W & Record<string, W>
        void row.set({ a: 1 }, { ttl: '30s' })
        void row.n!.set(2, { if: { expired: true } })
        void row.set(3, { ttl: 5, if: { expired: true } })
        void (ctx.batch as Batch)([{ key: [P0], value: 4, ttl: 9 }, { key: [P0, 'b'], value: 5, if: { expired: true } }])
        const refusedHere = [row.touch({ ttl: 5 }), row.remove({ ttl: 5 }), row.set(op.merge({ a: 1 }), { ttl: 5 }), row.set(1, { ttl: 0 }), row.n!.set(1, { ttl: 5 })]
        return Promise.all(refusedHere.map((r) => outcome(r).then((x) => { got.push(x instanceof FeroError ? x.hint : String(x)); return code(x) })))
      },
    })
    await call(line, m, 3, 'ttl', null)
    const hands = finish(line, m)
    assert.deepEqual(hands.map(brief), [
      ['goes', [[1, [P0], [], { a: 1 }], [2, [P0], ['n'], 2], [3, [P0], [], 3]]],
      ['goes', [[4, [P0], [], 4], [5, [P0], ['b'], 5]]],
      [['ended', ['bad-arg refused', 'bad-arg refused', 'field-ttl refused', 'bad-arg refused', 'field-ttl refused']], []],
    ])
    assert.deepEqual(hands.flatMap((h) => h.changes.map((c) => [c.write.ttl, c.write.guard.kind])),
      [[30_000, 'none'], [undefined, 'expired'], [5, 'expired'], [9, 'none'], [undefined, 'expired']])
    assert.match(got[0] as string, /touch\(\) out of the handler: it is not built there yet/)
  })
})

test('a write, a batch or an end a run makes after an await that left the step pokes the shell once each; one made in a step pokes none (spec/SHELL.md 2.8)', async () => {
  let pokes = 0
  await aroundMain({ client: (o) => new Client({ ...o, project: 'shop', lease: false }), poke: () => { pokes++ } }, async (line, m) => {
    let go: () => void = () => {}
    const outside = new Promise<void>((ok) => { go = ok })
    const never = new Promise<void>(() => {})
    const set = (ctx: Ctx, v: unknown): void => { void (ctx.at as { set(v: unknown): PromiseLike<Ack> }).set(v) }
    await open(line, m, {
      write: async (_: unknown, ctx: Ctx) => { set(ctx, 1); await outside; set(ctx, 2); await never },
      bulk: async (_: unknown, ctx: Ctx) => { await outside; void (ctx.batch as Batch)([{ key: [P0, 'a'], value: 3 }]); await never },
      end: async () => { await outside; return 'end' },
    })
    m.begin()
    await call(line, m, 5, 'write', null)
    await call(line, m, 6, 'bulk', null)
    await call(line, m, 7, 'end', null)
    assert.deepEqual(finish(line, m).map(brief), [['goes', [[1, [P0], [], 1]]]], 'the write made in the step goes at its finish')
    assert.equal(pokes, 0, 'what a run makes in a step pokes nothing')
    go()
    await settle()
    assert.equal(pokes, 3, 'the write, the batch and the end made outside a step poke once each')
    m.begin()
    assert.deepEqual(finish(line, m).map(brief), [['goes', [[2, [P0], [], 2]]], ['goes', [[1, [P0], ['a'], 3]]], [['ended', 'end'], []]], 'the step the pokes ask for hands each down')
    assert.equal(pokes, 3)
  })
})
