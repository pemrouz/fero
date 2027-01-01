// J-run (server/DESIGN.md 5.3; 2.9): a root call's run on a scripted line. A call up (kind 2) on the
// root runs its method's handler in the turn, with ctx.at and ctx.data the root (`methods.2`). All it
// writes goes by asks of its own, in a stream of the run's own (run-own.test.ts), and its end, of group
// "none", goes in an entry of call 1 once they are answered: its value, or a code and a reason
// (`methods.10`). A call on a row is a step, step.test.ts's.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { type ServerOpened, fero } from '../open.ts'
import { ANSWERS, CALL, OPENED } from '../items.ts'
import type { Ctx } from '../../client/src/types.ts'
import { answer, answerItem, aroundMain, callItem, opened, outcome, settle, take } from './stub.ts'
import { Client } from '../../client/src/client.ts'
import { DONE } from '../../client/src/codec/code.ts'
import { FeroError, refused } from '../../client/src/error.ts'
import { versionText } from '../../client/src/codec/version.ts'
import { type Ack } from '../../client/src/handle.ts'
import { Reader } from '../../client/src/codec/num.ts'
import { readValue } from '../../client/src/codec/value.ts'
import { positionBytes } from '../../client/test/script.ts'
import { op } from '../index.ts'
import { P0, P1, answerOwn, brief, call, code, drive, finish, open, step, withMain } from './runs.ts'

type W = { set(v: unknown, o?: unknown): PromiseLike<Ack>, touch(): PromiseLike<Ack>, connect(): unknown, changes(): unknown }
type Lens = W & { [k: string]: Lens }
type Batch = (writes: readonly unknown[], opts?: unknown) => PromiseLike<Ack[]>
const root = (ctx: Ctx): Lens => ctx.data as unknown as Lens

test('a call on the root runs with ctx.at and ctx.data the root; its end goes in an entry of call 1, of group "none", once what it wrote is answered', async () => {
  await withMain(async (line, m) => {
    const seen: string[] = []
    await open(line, m, { stamp(v: unknown, ctx: Ctx) { seen.push(String(ctx.at), String(ctx.data)); void root(ctx)[P0]!.set(v); return 'ok' } })
    await call(line, m, 4, 'stamp', 7)
    assert.ok(m.started(), 'a call up starts app code')
    assert.deepEqual(seen, ['orders', 'orders'])
    const first = step(line, m)
    assert.deepEqual([first.ends, first.own.length > 0], [[], true], 'the end waits for the write')
    await answerOwn(line, m, first.own)
    const { ends } = await drive(line, m)
    assert.deepEqual(ends.map((h) => [brief(h), h.link, h.ask]), [[['ended', 'ok'], 9, 4]])
    assert.equal(m.counts.calls, 1)
    assert.deepEqual(finish(line, m), [], 'an ended run hands down nothing more')
  })
})

test('a handler gives back its write\'s answer, awaited or not, alone or inside a value: a plain object of the fields it has', async () => {
  await withMain(async (line, m) => {
    await open(line, m, {
      handle: (v: unknown, ctx: Ctx) => root(ctx)[P0]!.set(v),
      async one(v: unknown, ctx: Ctx) { return await root(ctx)[P0]!.set(v) },
      async inside(v: unknown, ctx: Ctx) { return { sold: [await root(ctx)[P0]!.set(v)] } },
    })
    for (const [i, name] of ['handle', 'one', 'inside'].entries()) {
      await call(line, m, i, name, 1)
      const { ends: [h], own } = await drive(line, m)
      const gives = { key: [P0], version: versionText(0, 1 + own[0]!.ask.ask) }
      assert.deepEqual(brief(h!), ['ended', name === 'inside' ? { sold: [gives] } : gives], name)
    }
  })
})

test('a throw is threw with its text, sync or not, an Error or not; a FeroError\'s own code is the call\'s, with no reason where it says none; a value the codec does not take is threw (methods.10)', async () => {
  await withMain(async (line, m) => {
    await open(line, m, {
      raw() { throw 42 },
      async later() { await Promise.resolve(); throw new Error('late') },
      no() { throw refused('conflict', 'orders', { detail: 'taken' }) },
      bare() { throw refused('rule', 'orders') },
      bad: () => () => {},
    })
    for (const [k, name] of ['raw', 'later', 'no', 'bare', 'bad'].entries()) await call(line, m, k, name)
    assert.deepEqual(finish(line, m).map(brief), [
      [56, '42'], [56, 'late'], [50, 'fero: conflict (refused): taken'], [52, ''], [56, 'the return value: refused: Unencodable: a function'],
    ])
  })
})

test('a write after its run ended, or with a from, is refused at issue; connect(), changes() and past() in a handler are bad-arg, their hints naming what does the work (spec/METHODS.md pick 24)', async () => {
  await withMain(async (line, m) => {
    let late: (() => PromiseLike<Ack>[]) | null = null
    const got: string[] = []
    await open(line, m, {
      tries(_v: unknown, ctx: Ctx) {
        const mine = root(ctx)[P0]!
        for (const verb of ['connect', 'changes', 'past'] as const) {
          try { (mine as any)[verb](-1) } catch (e) { got.push(code(e), (e as FeroError).hint ?? '') }
        }
        late = () => [mine.set(2), mine.touch()]
        return outcome(mine.set(1, { from: {} })).then(code)
      },
    })
    await call(line, m, 0, 'tries')
    assert.deepEqual(finish(line, m).map(brief), [['ended', 'bad-arg refused']])
    assert.deepEqual([got[0], got[2], got[4]], Array(3).fill('bad-arg refused'))
    assert.match(got[1] as string, /get\(\{ when \}\)/)
    for (const hint of [got[3], got[5]]) assert.match(hint as string, /outside the handler/)
    for (const w of late!()) assert.equal(code(await outcome(w)), 'unknown refused')
  })
})

test('left of connect() in a handler, on a server, which serves the resource: an operator on ctx.data is no-such-method, not built yet, and not not-held; a function as its argument, and limit(), are unencodable (line.1, .2; spec/READS.md pick 18)', async () => {
  await withMain(async (line, m) => {
    const got: string[] = []
    await open(line, m, {
      ops(_v: unknown, ctx: Ctx) {
        const root = ctx.data as unknown as { filter(a: unknown): unknown, limit(n: number): unknown }
        const ops = [() => root.filter({ n: 1 }), () => root.filter({ by: 'n' }), () => root.filter((x: unknown) => x), () => root.limit(1)]
        for (const op of ops) got.push(code((() => { try { return op() } catch (e) { return e } })()))
        return null
      },
    })
    await call(line, m, 0, 'ops')
    assert.deepEqual(finish(line, m).map(brief), [['ended', null]])
    assert.deepEqual(got, ['no-such-method refused', 'no-such-method refused', 'unencodable refused', 'unencodable refused'])
  })
})

test('a handler\'s write wrong in two ways is refused with one code, on a row of either group: set(fn) takes no guard, whatever it says; its value is checked before its row\'s slot', async () => {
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
    await call(line, m, 7, 'twice')
    assert.deepEqual(finish(line, m).map(brief), [['ended', Array(5).fill('bad-arg refused')]])
  })
})

test('T1: a method the resource does not have, or one opened with none, ends the call no-such-method, its reason the names there are, and no handler runs (spec/METHODS.md pick 14)', async () => {
  await withMain(async (line, m) => {
    await open(line, m, { a() { return 1 }, c() { return 2 } })
    await call(line, m, 0, 'b')
    assert.deepEqual(finish(line, m).map(brief), [[22, 'a, c']])
  })
  await withMain(async (line, m) => {
    await open(line, m, undefined)
    await call(line, m, 0, 'a')
    assert.deepEqual(finish(line, m).map(brief), [[22, '']])
  })
})

test('the runs\' entries go before the own asks in one call 1, in the order the runs started', async () => {
  await withMain(async (line, m) => {
    const h = await open(line, m, { one() { return 1 }, two() { return 2 } })
    void h.set([P0, 'x'], 1)
    await call(line, m, 0, 'two')
    await call(line, m, 1, 'one')
    const from = line.calls.length
    m.finish()
    const call1 = line.calls.slice(from).find((c) => c.call === 'handIn')
    assert.ok(call1 !== undefined && call1.call === 'handIn')
    assert.deepEqual(call1.ends.map((x) => x.ask), [0, 1])
    assert.ok(call1.own.length > 0, 'the own asks after')
  })
})

test('methods is checked at the open: an object of functions', async () => {
  await withMain(async (line, m) => {
    const why = async (o: unknown): Promise<string> => code(await outcome(fero('orders', { server: true, methods: o })))
    assert.equal(await why(5), 'config refused')
    assert.equal(await why([() => 1]), 'config refused')
    assert.equal(await why({ a: 1 }), 'config refused')
    assert.deepEqual(line.calls, [])
  })
})

test('T3: an open gives call 8 the names of its methods; they never change while the server runs (spec/METHODS.md pick 15)', async () => {
  await withMain(async (line, m) => {
    const run = (): number => 1
    const methods = { total: run, add: { at: 'row', run }, part: { at: 'partition', run }, any: { at: 'any', run } }
    const p = fero('orders', { server: true, methods })
    line.takes.push(take([OPENED, opened(1)]))
    m.turn()
    const f = await p as ServerOpened
    const opts = (): unknown[] => line.calls.flatMap((c) => (c.call === 'open' ? [readValue(new Reader(c.opts))] : []))
    const table = { methods: 'total, add, part, any' }
    assert.deepEqual(opts(), [table])
    const other = /methods or a check other than its first open in this life gave/
    const refusedAs = async (name: string, o: object, why = other): Promise<void> => {
      const e = await outcome(fero(name, { server: true, ...o }))
      assert.ok(e instanceof FeroError && e.code === 'config', String(e))
      assert.match(e.message, why)
    }
    // Beside it while it is open: none, not even the same ones.
    await refusedAs('orders', { methods })
    const beside = await outcome(fero('orders', { server: true })) as ServerOpened
    assert.ok(!(beside instanceof Error), 'an open with no methods joins the first')
    // Again after its last close: the same names at the same places, or it is refused.
    beside.close()
    f.close()
    line.calls.length = 0
    await refusedAs('orders', {})
    await refusedAs('orders', { methods: { ...methods, more: run } })
    assert.deepEqual(opts(), [], 'no call 8 for a refused open')
    void fero('orders', { server: true, methods: { ...methods, total: () => 2 } })
    assert.deepEqual(opts(), [table])
    // A resource opened first with none has none for the life; no method is no table.
    void fero('plain', { server: true, methods: {} })
    void fero('plain', { server: true })
    await refusedAs('plain', { methods })
    // A refusal gives the names' first 1,000 characters.
    void fero('wide', { server: true, methods: { ['m'.repeat(996)]: run, ['\u{1F600}']: run } })
    void fero('wider', { server: true, methods: { ['m'.repeat(997)]: run, ['\u{1F600}']: run } })
    assert.deepEqual(opts().slice(1), [{}, { methods: `${'m'.repeat(996)}, \u{1F600}` }, { methods: `${'m'.repeat(997)}, \ufffd...` }])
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

test('A2\'s S1: ctx.batch in a call on the root is one own ask of count n in the run\'s stream, its Acks from the answer\'s list (5.8 pick 11)', async () => {
  await withMain(async (line, m) => {
    let b: PromiseLike<Ack[]> | null = null
    await open(line, m, {
      bulk(_v: number, ctx: Ctx) {
        b = (ctx.batch as unknown as Batch)([{ key: [P1, 'a'], value: 1 }, { key: [P1, 'b'], remove: true }])
        return 'ok'
      },
    })
    await call(line, m, 2, 'bulk', 0)
    const first = step(line, m)
    await answerOwn(line, m, first.own.filter((o) => o.ask.kind === 'hint'))
    const writes = step(line, m).own.filter((o) => o.ask.kind === 'write')
    assert.equal(writes.length, 1)
    for (const o of writes) {
      assert.deepEqual([o.ask.item, ...(o.ask.more ?? [])].map((i) => (i?.kind === 'write' ? [i.write.change.type, i.write.change.path] : null)), [['update', ['a']], ['remove', ['b']]])
      assert.notEqual(o.ask.numbers.stream, m.client()?.session.id, 'in the run\'s own stream')
    }
    line.takes.push(take(...writes.map((o): [number, Uint8Array] => [ANSWERS, answerItem(0, answer(o.ask.ask, DONE, {
      version: { epoch: 0, seq: 9 }, result: { value: [[positionBytes(0, 8)], [positionBytes(0, 9)]] },
    }))])))
    m.turn()
    await settle()
    const acks = await outcome(b!) as Ack[]
    assert.deepEqual(acks.map((a) => [a.key, a.version]), [[[P1, 'a'], versionText(0, 8)], [[P1, 'b'], versionText(0, 9)]])
  })
})

test('A2\'s S1 and C2: in a handler, a batch is checked as a client\'s, and a field write\'s or a field item\'s ttl or while is field-ttl, a row\'s or a row item\'s while bad-arg in either group; nothing goes down (5.8 picks 9 and 10, 5.17 pick 1; field-records.2)', async () => {
  await withMain(async (line, m) => {
    const got: unknown[] = []
    await open(line, m, {
      async bad(_v: number, ctx: Ctx) {
        const at = root(ctx)[P0]!
        const batch = ctx.batch as unknown as Batch
        const all = [
          at.a!.set(1, { ttl: 5 }),
          at.a!.set(1, { while: 'session' }),
          batch([{ key: [P0], value: 1 }, { key: [P0, 'a'], value: 2, ttl: 5 }]),
          batch([{ key: [P0, 'a'], value: 1 }, { key: [P1, 'a'], value: 2 }]),
          batch([{ key: [P0, 'a'], value: 1 }, { key: [P0, 'b'], value: 2 }], { from: {} }),
          batch([{ key: [P0, 'a'] }]),
          batch([]), ...[P0, P1].flatMap((p) => [root(ctx)[p]!.set(1, { while: 'session' }), batch([{ key: [p], value: 1, while: 'session' }, { key: [p, 'b'], value: 2 }])]),
          ...[at.set(1, { timeout: 5 }), (at as unknown as { touch(o: unknown): unknown }).touch({ timeout: 5 }), at.set((n: unknown) => n, { timeout: 5 }), batch([{ key: [P0], value: 1 }], { timeout: 5 })],
        ]
        for (const p of all) got.push(await Promise.resolve(p).then((v) => v, (e: unknown) => e))
        return 'ok'
      },
    })
    await call(line, m, 7, 'bad', 0)
    assert.deepEqual(got.map((x) => (Array.isArray(x) ? x : code(x))), [
      'field-ttl refused', 'field-ttl refused', 'field-ttl refused', 'cross-partition refused', 'bad-arg refused', 'bad-arg refused', [], ...Array(8).fill('bad-arg refused'),
    ])
    assert.deepEqual([(got[2] as FeroError).key, got.slice(7, 11).every((e) => /a handler's writes ride no session with a lease/.test((e as FeroError).hint)), got.slice(11).every((e) => /the call that runs the handler has its own/.test((e as FeroError).hint))], [[P0, 'a'], true, true])
    const s = step(line, m)
    assert.deepEqual(s.ends.map(brief), [['ended', 'ok']], 'nothing but the end goes down')
    assert.deepEqual(s.own.filter((o) => o.ask.kind === 'write'), [])
  })
})

test('a write, a batch and an end a run makes after an await that left the step poke the shell; one made in a step pokes none (spec/SHELL.md 2.8)', async () => {
  let pokes = 0
  await aroundMain({ client: (o) => new Client({ ...o, project: 'shop', lease: false }), poke: () => { pokes++ } }, async (line, m) => {
    let go: () => void = () => {}
    const outside = new Promise<void>((ok) => { go = ok })
    const never = new Promise<void>(() => {})
    const set = (ctx: Ctx, v: unknown): void => { void root(ctx)[P0]!.set(v) }
    await open(line, m, {
      write: async (_: unknown, ctx: Ctx) => { set(ctx, 1); await outside; set(ctx, 2); await never },
      bulk: async (_: unknown, ctx: Ctx) => { await outside; void (ctx.batch as unknown as Batch)([{ key: [P0, 'a'], value: 3 }]); await never },
      end: async () => { await outside; return 'end' },
    })
    m.begin()
    await call(line, m, 5, 'write')
    await call(line, m, 6, 'bulk')
    await call(line, m, 7, 'end')
    // The write made in the step goes at its finish, with the hint before it.
    const { own } = await drive(line, m)
    assert.deepEqual([own.length, pokes], [1, 0], 'what a run makes in a step pokes nothing')
    go()
    await settle()
    assert.equal(pokes, 2, 'made outside a step: the client pokes for its write and its batch, the run for its end')
    m.begin()
    const last = await drive(line, m)
    assert.deepEqual([last.ends.map(brief), last.own.length, pokes], [[['ended', 'end']], 2, 2], 'the step the pokes ask for takes each down')
  })
})
