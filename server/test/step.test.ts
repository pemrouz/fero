// A step (spec/STEPS.md; server/handler/step.ts, steps.ts): a call on a row, whose handler acts alone
// in its partition. What it asks of its slot leader goes down as questions of call 10, which a judge
// on the scripted line answers in the call (asks.ts). A look asks with all the step has written, its
// end keeps them; a refused write leaves the step; a clash runs the handler again; a partition's steps
// go one behind another; and nothing outside is reached or waited for.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { CALL, LEADERSHIP } from '../items.ts'
import type { Ctx } from '../../client/src/types.ts'
import { SAID } from '../handler/ask.ts'
import { aroundMain, callItem, leadership, outcome, settle, take, type Script } from './stub.ts'
import type { Asked } from './asks.ts'
import type { Main } from '../main.ts'
import { Client } from '../../client/src/client.ts'
import { BAD_ARG } from '../../client/src/codec/code.ts'
import { FeroError, refused } from '../../client/src/error.ts'
import { Writer } from '../../client/src/codec/num.ts'
import { putValue } from '../../client/src/codec/value.ts'
import { versionText } from '../../client/src/codec/version.ts'
import { type Ack } from '../../client/src/handle.ts'
import { DEEP } from '../../client/src/key.ts'
import { op } from '../index.ts'
import { P0, Q0, asked, code, finish, on, open, withMain } from './runs.ts'

type W = { set(v: unknown, o?: unknown): PromiseLike<Ack>, remove(o?: unknown): PromiseLike<Ack>, touch(o?: unknown): PromiseLike<Ack>, get(o?: unknown): Promise<any> }
type Lens = W & { [k: string]: Lens }
type Batch = (writes: readonly unknown[], opts?: unknown) => PromiseLike<Ack[]>
type Run = (arg: any, at: Lens, ctx: { data: Lens, batch: Batch, now(): number, id(): string, signal: AbortSignal }) => unknown

/** Handlers written on `ctx.at`. */
const steps = (all: Record<string, Run>): Record<string, unknown> =>
  Object.fromEntries(Object.entries(all).map(([k, run]) => [k, (arg: unknown, ctx: Ctx) => run(arg, ctx.at as unknown as Lens, ctx as never)]))

/** `fn` with `orders` opened with these handlers. */
const withSteps = (all: Record<string, Run>, fn: (line: Script, m: Main) => Promise<void>): Promise<void> =>
  withMain(async (line, m) => { await open(line, m, steps(all)); await fn(line, m) })

const read = (p: PromiseLike<unknown>): Promise<unknown> => Promise.resolve(p).then((v) => v, (e: unknown) => e)
/** A call up of `method` with `arg` on a row, for a take of several. */
const callOf = (ask: number, arg: unknown, row: string, method = 'buy'): [number, Uint8Array] => [CALL, callItem(9, ask, method, arg, [row])]
const turns = async (n: number): Promise<void> => { for (let k = 0; k < n; k++) await Promise.resolve() }

test('a call on a row runs with ctx.at on its path and ctx.data the root, and its writes go down with its end, in one question and no entry of call 1 (method-steps.1)', async () => {
  let w: PromiseLike<Ack> | null = null
  await withSteps({ stamp: (v, at, ctx) => { w = at.set(v); return `${String(at)} ${String(ctx.data)}` } }, async (line, m) => {
    const all = await on(line, m, 4, 'stamp', 7, ['n'])
    assert.deepEqual(all.map(asked), [['ended', `orders.${P0}.n orders`, ['n', 7]]])
    assert.deepEqual([all[0]!.link, all[0]!.ask, all[0]!.first, all[0]!.behind], [9, 4, true, false])
    assert.deepEqual({ ...await outcome(w!) as Ack }, { key: [P0, 'n'] }, 'its Ack has no version: the write is numbered as the batch that holds it is')
    assert.deepEqual(finish(line, m), [])
    assert.equal(line.calls.filter((c) => c.call === 'handIn').length, 0)
  })
})

test('a get() asks with every write made so far, and gives what is there with them on it: another\'s row with its version, the step\'s own with none, no row as undefined, each frozen', async () => {
  await withSteps({
    async reads(_v, at) {
      const had = await at.get({ version: true })
      at.n!.set(2)
      const now = await at.get({ version: true })
      const n = await at.n!.get()
      at.remove()
      return { had, now: now.value, own: now.version === undefined, frozen: Object.isFrozen(now.value), n, gone: await at.get() === undefined }
    },
  }, async (line, m) => {
    line.judge.put([P0], { n: 1 })
    assert.deepEqual((await on(line, m, 0, 'reads')).map(asked), [
      ['look', ['row']],
      ['look', ['row'], ['n', 2]],
      ['look', ['row.n'], ['n', 2]],
      ['look', ['row'], ['n', 2], ['', undefined]],
      ['ended', { had: { value: { n: 1 }, version: versionText(0, 1) }, now: { n: 2 }, own: true, frozen: true, n: 2, gone: true }, ['n', 2], ['', undefined]],
    ])
    assert.equal(line.judge.rows.size, 0, 'the end kept both writes')
  })
})

test('a get() of a field asks for that place alone, and gives there what a read elsewhere gives', async () => {
  const row = { list: [{ n: 1 }, 5], word: 'abc', none: null, bytes: Uint8Array.of(7, 8), o: { deep: { n: 2 } } }
  const reads: readonly [readonly string[], unknown][] = [
    [['o', 'deep', 'n'], 2], [['o', 'deep'], { n: 2 }], [['list', '0', 'n'], 1], [['list', '1'], 5], [['list', '2'], undefined],
    [['gone', 'n'], undefined], [['o', 'gone', 'n'], undefined], [['none', 'n'], undefined], [['bytes', '1'], 8],
    [['word', 'length'], undefined], [['list', 'length'], 'bad-path refused'], [['list', '01'], 'bad-path refused'],
  ]
  const at = (lens: Lens, path: readonly string[]): Lens => path.reduce((l, s) => l[s]!, lens)
  await withSteps({
    read: async (k: number, lens) => read(at(lens, reads[k]![0]).get()).then((v) => v instanceof FeroError ? code(v) : { v, frozen: Object.isFrozen(v) }),
    half: (_v, lens) => lens['\ud800']!.get(),
  }, async (line, m) => {
    line.judge.put([P0], row)
    for (const [k, [path, want]] of reads.entries()) {
      const [look, end] = await on(line, m, k, 'read', k)
      assert.deepEqual(asked(look!), ['look', [['row', ...path].join('.')]])
      assert.deepEqual(asked(end!), ['ended', typeof want === 'string' ? want : { v: want, frozen: true }], path.join('.'))
    }
    // A step with no UTF-8 form names no field: it goes down in no question, and reads nothing.
    assert.deepEqual((await on(line, m, 99, 'half')).map(asked), [['look', ['row']], ['ended', undefined]])
  })
})

test('a write awaited is a look, and its Ack holds the op\'s result; one given back holds it too', async () => {
  await withSteps({
    async sell(n, at) { return (await at.stock!.set(op.incr(-n, { min: 0 }))).value },
    give: (n, at) => at.stock!.set(op.incr(n)),
  }, async (line, m) => {
    line.judge.put([P0], { stock: 5 })
    const all = await on(line, m, 0, 'sell', 2)
    assert.deepEqual(all.map(asked), [['look', [], ['stock', -2]], ['ended', 3, ['stock', -2]]])
    assert.deepEqual(all[0]!.writes[0]!.op, { kind: 'bounded', min: { value: 0 }, max: null })
    assert.deepEqual(asked((await on(line, m, 1, 'give', 4)).at(-1)!), ['ended', { key: [P0, 'stock'], value: 7 }, ['stock', 4]])
  })
})

test('a write refused rejects with the code, the key and the current version, and leaves the step: what follows is asked without it (method-steps.2)', async () => {
  await withSteps({
    async tries(_v, at) {
      const e = await read(at.set(1, { if: { absent: true } }))
      at.n!.set(2)
      return [code(e), (e as FeroError).key, (e as FeroError).current]
    },
  }, async (line, m) => {
    line.judge.put([P0], { n: 1 })
    assert.deepEqual((await on(line, m, 0, 'tries')).map(asked), [
      ['look', [], ['', 1]],
      ['ended', ['conflict refused', [P0], versionText(0, 1)], ['n', 2]],
    ])
  })
})

test('a refusal no one read when the handler returned ends the call by its code, found at issue or by the end; one that was read does not (error-shape.2)', async () => {
  await withSteps({
    issue: (_v, at) => { void at.a!.set(1); void at.b!.set(2, { if: { absent: false } }); return 'ok' },
    end: (_v, at) => { void at.a!.set(1); void at.set(2, { if: { absent: true } }); return 'ok' },
    async heard(_v, at) { void at.a!.set(1); void read(at.set(2, { if: { absent: true } })); return 'ok' },
  }, async (line, m) => {
    line.judge.put([P0], { a: 0 })
    const issue = await on(line, m, 0, 'issue')
    assert.deepEqual([issue.length, issue[0]!.end!.code, issue[0]!.writes.length], [1, BAD_ARG, 0])
    const end = await on(line, m, 1, 'end')
    assert.deepEqual(end.map((q) => [q.end!.code, q.writes.length]), [[0, 2], [50, 0]], 'the end is asked again as a refusal, with no write')
    assert.equal(end[1]!.end!.value, '', 'its code says it all')
    assert.deepEqual(asked((await on(line, m, 2, 'heard')).at(-1)!), ['ended', 'ok', ['a', 1]])
    assert.deepEqual([...line.judge.rows.values()].map((r) => r.value), [{ a: 1 }], 'only the last kept a write')
  })
})

test('a throw ends the call threw with its text, or by a FeroError\'s own code, and keeps no write; so does a value the codec does not take (methods.10)', async () => {
  await withSteps({
    boom: (_v, at) => { at.set(1); throw new Error('boom') },
    raw: () => { throw 42 },
    no: (_v, at) => { at.set(1); throw refused('conflict', 'orders', { detail: 'taken' }) },
    bad: (_v, at) => { at.set(1); return () => {} },
    async later(_v, at) { await at.get(); throw new Error('late') },
  }, async (line, m) => {
    const last = async (k: number, name: string): Promise<unknown> => asked((await on(line, m, k, name)).at(-1)!)
    assert.deepEqual(await last(0, 'boom'), [56, 'boom'])
    assert.deepEqual(await last(1, 'raw'), [56, '42'])
    assert.deepEqual(await last(2, 'no'), [50, 'fero: conflict (refused): taken'])
    assert.deepEqual(await last(3, 'bad'), [56, 'the return value: refused: Unencodable: a function'])
    assert.deepEqual(await last(4, 'later'), [56, 'late'])
    assert.equal(line.judge.rows.size, 0)
  })
})

/** What is said to an end whose writes have no result. */
const stood = (q: Asked): Uint8Array => {
  const w = new Writer(16)
  w.u8(SAID.stands)
  for (const _ of q.writes) putValue(w, undefined)
  return w.copy()
}

/** What the judge says in place of its own answer: only its code. */
const says = (what: number) => (): Uint8Array => Uint8Array.of(what)

test('a clash runs the handler again from its start, with the same ids: what the try before waits for never comes, and its signal aborts (method-steps.6)', async () => {
  const ids: string[] = [], after: string[] = []
  const signals: AbortSignal[] = []
  let another: (() => void) | null = null
  await withSteps({
    async take(_v, at, ctx) {
      ids.push(ctx.id())
      signals.push(ctx.signal)
      const n = await at.n!.get()
      another?.()
      const again = await at.n!.get()
      after.push(`${n} ${again}`)
      at.n!.set(again + 1)
      return again
    },
  }, async (line, m) => {
    line.judge.put([P0], { n: 1 })
    another = () => { another = null; line.judge.put([P0], { n: 10 }) }
    const all = await on(line, m, 0, 'take')
    assert.deepEqual(all.map((q) => [q.first, ...asked(q)]), [
      [true, 'look', ['row.n']], [false, 'look', ['row.n']],
      [true, 'look', ['row.n']], [false, 'look', ['row.n']], [false, 'ended', 10, ['n', 11]],
    ])
    assert.deepEqual(after, ['10 10'], 'the first try never went past the clash')
    assert.deepEqual([ids.length, ids[0] === ids[1]], [2, true])
    assert.deepEqual(signals.map((s) => s.aborted), [true, true])
  })
})

test('a call that clashes eight times ends conflict, and says it was beaten', async () => {
  let ran = 0
  await withSteps({ async busy(_v, at) { ran++; await at.get(); return 1 } }, async (line, m) => {
    line.judge.instead = (q) => (q.end === null ? says(SAID.clash)() : null)
    const all = await on(line, m, 0, 'busy')
    assert.deepEqual([ran, all.length], [8, 9])
    assert.deepEqual(asked(all[8]!), [50, `8 tries, each beaten by another write to ${P0}`])
  })
})

test('a row\'s calls run one at a time, in the order they came: the next handler starts when the one before has ended, and its question goes behind that end (method-steps.7)', async () => {
  const saw: string[] = []
  await withSteps({
    async buy(who, at) {
      saw.push(`${who} in`)
      const n = await at.n!.get()
      at.n!.set(n - 1)
      saw.push(`${who} out`)
      return n
    },
  }, async (line, m) => {
    line.judge.put([P0], { n: 5 })
    line.judge.put([Q0], { n: 50 })
    const from = line.calls.length
    line.takes.push(take(...['a', 'b', 'c'].map((who, k) => callOf(k, who, P0)), callOf(3, 'd', Q0)))
    m.turn()
    await settle()
    assert.deepEqual(saw, ['a in', 'd in', 'a out', 'd out', 'b in', 'b out', 'c in', 'c out'])
    assert.deepEqual(line.judge.calls.map((qs) => qs.map((q) => [q.ask, q.behind, q.end === null ? 'look' : q.end.value])), [
      [[0, false, 'look'], [3, false, 'look']],
      [[0, false, 5], [1, true, 'look'], [3, false, 50]],
      [[1, false, 4], [2, true, 'look']],
      [[2, false, 3]],
    ], 'one line call a round for both rows')
    assert.deepEqual(line.calls.slice(from).filter((c) => c.call === 'step').length, 4)
    assert.deepEqual([...line.judge.rows.values()].map((r) => r.value), [{ n: 2 }, { n: 49 }])
  })
})

test('when an end does not stand, the question behind it is skipped and asked again, its handler not run again', async () => {
  const saw: string[] = []
  await withSteps({
    async buy(who, at) {
      saw.push(who)
      const n = await at.n!.get()
      at.n!.set(n - 1)
      return n
    },
  }, async (line, m) => {
    line.judge.put([P0], { n: 5 })
    let once = true
    line.judge.instead = (q) => {
      if (!once || q.ask !== 0 || q.end === null) return null
      once = false
      return says(SAID.clash)()
    }
    line.takes.push(take(callOf(0, 'a', P0), callOf(1, 'b', P0)))
    m.turn()
    await settle()
    assert.deepEqual(saw, ['a', 'b', 'a'])
    assert.deepEqual(line.judge.calls.map((qs) => qs.map((q) => [q.ask, q.first, q.behind, q.end?.value ?? 'look'])), [
      [[0, true, false, 'look']],
      [[0, false, false, 5], [1, true, true, 'look']],
      [[0, true, false, 'look']],
      [[0, false, false, 5], [1, true, true, 'look']],
      [[1, false, false, 4]],
    ])
  })
})

test('nothing past the partition: a write, an assignment, a batch, a room or a read there is cross-partition, and a method call, a wait, connect() and changes() are bad-arg (method-steps.9)', async () => {
  const got: unknown[] = []
  await withSteps({
    async out(_v, at, { data, batch }) {
      const other = data.other as Lens
      for (const p of [other.set(1), other.set(() => 1), other.touch(), batch([{ key: ['other'], value: 1 }]), other.get(), data.get(),
        (at as any).out(), at.get({ when: () => true })]) got.push(await read(p))
      for (const verb of ['connect', 'changes']) try { (at as any)[verb]() } catch (e) { got.push(e) }
      data.other = 1 as never
      return 'ok'
    },
  }, async (line, m) => {
    const all = await on(line, m, 0, 'out')
    assert.deepEqual(got.map(code), [...Array(5).fill('cross-partition refused'), 'cross-partition refused', ...Array(4).fill('bad-arg refused')])
    assert.match((got[0] as FeroError).message, new RegExp(`a write outside ${P0}, which the method was called on`))
    assert.match((got[4] as FeroError).message, /a read outside/)
    assert.match((got[0] as FeroError).hint ?? '', /called on the root/)
    assert.equal(all.length, 1, 'nothing of it went down but the end')
    assert.equal(all[0]!.end!.code, 13, 'and the assignment no one read ends the call')
  })
})

test('a handler that waits for something outside is given until the main thread\'s next step, then ended rule-timeout; what it does after goes nowhere (method-steps.9)', async () => {
  let pokes = 0
  let go: () => void = () => {}
  const outside = new Promise<void>((ok) => { go = ok })
  let late: unknown = null
  await aroundMain({ client: (o) => new Client({ ...o, project: 'shop', lease: false }), poke: () => { pokes++ } }, async (line, m) => {
    await open(line, m, steps({
      async out(_v, at) { at.set(1); await outside; late = await read(at.set(2)) },
      // Microtasks alone are no wait.
      async near(_v, at) { await turns(50); at.set(3); return 'ok' },
    }))
    assert.deepEqual(await on(line, m, 0, 'out'), [])
    assert.deepEqual([pokes, m.due() !== null], [1, true], 'it asks for that step')
    finish(line, m)
    m.begin()
    await settle()
    const last = line.judge.calls.at(-1)!.at(-1) as Asked
    assert.deepEqual([last.end!.code, last.writes.length], [54, 0])
    assert.match(String(last.end!.value), /waits for something outside/)
    go()
    await settle()
    assert.deepEqual([code(late), line.judge.rows.size], ['unknown refused', 0])
    assert.deepEqual(asked((await on(line, m, 1, 'near')).at(-1)!), ['ended', 'ok', ['', 3]])
    m.begin()
    assert.equal(m.due(), null)
  })
})

test('after 64 rounds other work has its turn: the main thread\'s next step goes on', async () => {
  let pokes = 0
  await aroundMain({ client: (o) => new Client({ ...o, project: 'shop', lease: false }), poke: () => { pokes++ } }, async (line, m) => {
    await open(line, m, steps({ async reads(n, at) { for (let k = 0; k < n; k++) await at.get(); return 'ok' } }))
    assert.equal((await on(line, m, 0, 'reads', 100)).length, 64)
    assert.equal(pokes, 1)
    m.begin()
    await settle()
    assert.equal(line.judge.calls.length, 101)
    assert.deepEqual(asked(line.judge.calls.at(-1)![0]!), ['ended', 'ok'])
  })
})

test('a step whose group\'s copy leads no more, or whose end comes late, is let go with no word; so is one whose resource closes (stream-numbers.13)', async () => {
  const after: string[] = []
  const reads: Run = async (_v, at) => { try { await at.get(); after.push('read') } catch (e) { after.push(code(e)) } }
  await withSteps({ reads }, async (line, m) => {
    line.judge.instead = says(SAID.late)
    assert.equal((await on(line, m, 0, 'reads')).length, 1)
    line.judge.instead = () => null
    line.takes.push(take(callOf(1, null, P0, 'reads'), [LEADERSHIP, leadership(0, false, 1)]))
    m.turn()
    await settle()
    assert.deepEqual([after, line.judge.calls.length], [[], 1], 'the second asked nothing')
    line.takes.push(take([LEADERSHIP, leadership(0, true, 2)]))
    m.turn()
    await on(line, m, 2, 'reads')
    assert.deepEqual(after, ['read'], 'one that comes in the new term runs')
  })
  await withMain(async (line, m) => {
    const o = await open(line, m, steps({ reads }))
    line.takes.push(take(callOf(0, null, P0, 'reads')))
    m.turn()
    assert.equal(await o.close(), true)
    await settle()
    assert.deepEqual([after, line.judge.calls.length], [['read'], 0])
  })
})

test('a look whose rows are past the room is asked again with room for them, and is no try more', async () => {
  let ran = 0
  await withSteps({ async big(_v, at) { ran++; return (await at.get()).length } }, async (line, m) => {
    line.judge.put([P0], 'x'.repeat(200_000))
    let short = true
    line.judge.instead = () => {
      if (!short) return null
      short = false
      // 200,100 as a varint.
      return Uint8Array.of(SAID.short, 0xa4, 0x9b, 0x0c)
    }
    assert.deepEqual((await on(line, m, 0, 'big')).map((q) => [q.first, ...asked(q)]), [
      [true, 'look', ['row']], [true, 'look', ['row']], [false, 'ended', 200_000],
    ])
    assert.equal(ran, 1)
  })
})

test('a batch is one of the step\'s writes: its Acks in order, or it leaves the step whole and rejects with the item at fault', async () => {
  await withSteps({
    async bulk(_v, at, { batch }) {
      const acks = await batch([{ key: [P0, 'a'], value: 1 }, { key: [P0, 'n'], value: op.incr(2) }])
      const e = await read(batch([{ key: [P0, 'b'], value: 1 }, { key: [P0, 'c'], value: 2, if: { present: true } }])) as FeroError
      at.d!.set(4)
      return [acks.map((a) => [a.key, a.value]), code(e), e.key, await batch([])]
    },
  }, async (line, m) => {
    line.judge.put([P0], { n: 1 })
    assert.deepEqual(asked((await on(line, m, 0, 'bulk')).at(-1)!), [
      'ended', [[[[P0, 'a'], undefined], [[P0, 'n'], 3]], 'conflict refused', [P0, 'c'], []], ['a', 1], ['n', 2], ['d', 4],
    ])
  })
})

test('set(fn) looks, calls fn once with what is there and writes what it gives with no guard; undefined writes nothing, a throw is its own, and one not awaited is waited for', async () => {
  let calls = 0
  await withSteps({
    async fns(_v, at) {
      const ack = await at.n!.set((n: number) => { calls++; return n + 1 })
      const none = await at.n!.set(() => undefined)
      const e = await read(at.n!.set(() => { throw new Error('mine') }))
      const op1 = await read(at.set(() => 1, { if: { present: true } }))
      return [ack.key, none, code(e), code(op1), await at.n!.get()]
    },
    loose: (_v, at) => { void at.n!.set((n: number) => n * 10); return 'ok' },
  }, async (line, m) => {
    line.judge.put([P0], { n: 1 })
    const all = await on(line, m, 0, 'fns')
    assert.deepEqual(asked(all.at(-1)!), ['ended', [[P0, 'n'], undefined, 'error: mine', 'bad-arg refused', 2], ['n', 2]])
    assert.deepEqual([calls, all.at(-1)!.writes[0]!.guard], [1, { kind: 'none' }])
    assert.deepEqual((await on(line, m, 1, 'loose')).map(asked), [['look', ['row.n']], ['ended', 'ok', ['n', 20]]])
  })
})

test('a step\'s write takes each condition, a ttl, a touch and an op as a client\'s does; what it cannot take is refused as it is made (spec/SURFACE.md 5.5, 5.11, 5.13, 5.16)', async () => {
  const lock = { name: 'job', token: versionText(0, 3) }
  const hints: string[] = []
  await withSteps({
    all(_v, at, { batch }) {
      at.set({ a: 1 }, { ttl: '30s', if: { absent: true } })
      at.n!.set(1, { if: { present: true } })
      at.n!.set(2, { if: { equals: { b: [1, null] } } })
      at.n!.remove({ if: { expired: true } })
      at.set(op.merge({ b: 1 }), { if: { lock } })
      at.touch({ ttl: '1h' })
      at.touch()
      batch([{ key: [P0], value: 4, ttl: 9 }, { key: [P0, 'b'], value: 5, if: { version: versionText(0, 7) } }])
      const no = [
        at.set(1, { if: { absent: false } }), at.set(1, { if: { equals: () => 4 } }), at.set(1, { if: { lock: { name: 'job', token: 3 } } }),
        at.n!.set(1, { ttl: 5 }), at.remove({ ttl: 5 }), at.set(1, { while: 'session' }), at.set(1, { from: {} }), at.n!.touch({ ttl: 5 }),
        at.n!.set(op.push()), at.n!.set(op.merge({ a: 1 })), at.set('x'.repeat(2 ** 20)),
        batch([{ key: [P0, 'a'], value: 'x'.repeat(600_000) }, { key: [P0, 'b'], value: 'x'.repeat(600_000) }]),
        at.set(1, { timeout: '1s' }),
      ]
      return Promise.all(no.map((p) => read(p).then((e) => { hints.push((e as FeroError).hint ?? ''); return code(e) })))
    },
  }, async (line, m) => {
    // Judged as if each stood.
    line.judge.instead = (q) => stood(q)
    const [q] = await on(line, m, 3, 'all')
    assert.deepEqual(q!.end!.value, [
      'bad-arg refused', 'unencodable refused', 'bad-position refused', 'field-ttl refused', 'bad-arg refused', 'bad-arg refused', 'bad-arg refused', 'bad-path refused',
      'bad-arg refused', 'bad-arg refused', 'too-large refused', 'too-large refused', 'bad-arg refused',
    ])
    assert.deepEqual(q!.writes.map((w) => [w.change.type, w.guard.kind, w.ttl, w.op?.kind]), [
      ['update', 'absent', 30_000, undefined], ['update', 'present', undefined, undefined], ['update', 'equals', undefined, undefined], ['remove', 'expired', undefined, undefined],
      ['update', 'lock', undefined, 'merge'], ['update', 'none', 3_600_000, 'touch'], ['update', 'none', undefined, 'touch'],
      ['update', 'none', 9, undefined], ['update', 'version', undefined, undefined],
    ])
    assert.match(hints[5]!, /a handler's writes ride no session with a lease/)
    assert.match(hints[12]!, /the call that runs the handler has its own/)
  })
})

test('a room\'s rows are read whole, by the last step of their keys, with the step\'s own writes on them; room.set and room.remove are writes of the step, and a room\'s assignment throws', async () => {
  // Only tests hold a resource at depth 2 (spec/SURFACE.md 5.9, the client's room forms, item 3).
  DEEP.add('orders')
  try {
    await withSteps({
      async room(_v, at, { data }) {
        at.b!.set(2)
        const all = await at.get()
        const versioned = code(await read(at.get({ version: true })))
        void at.remove()
        void at.set({ x: 1 })
        const bad = code(await read(at.set([1])))
        try { data[P0] = {} as never } catch (e) { return [all, Object.isFrozen(all), versioned, bad, code(e)] }
      },
    }, async (line, m) => {
      line.judge.put([P0, 'c'], 3)
      line.judge.put([P0, 'a'], 1)
      line.judge.put(['other', 'a'], 9)
      line.judge.instead = (q) => (q.writes.length === 3 ? stood(q) : null)
      const [look, end] = await on(line, m, 0, 'room')
      assert.deepEqual([look!.reads, look!.writes.map((w) => w.change.rows)], [[{ room: true, key: [P0], path: [] }], [[P0, 'b']]])
      assert.deepEqual(end!.end!.value, [{ a: 1, b: 2, c: 3 }, true, 'bad-arg refused', 'bad-arg refused', 'bad-path refused'])
      assert.deepEqual(end!.writes.map((w) => [w.change.type, w.room === true, w.change.value]), [['update', false, 2], ['remove', true, undefined], ['update', true, { x: 1 }]])
    })
  } finally {
    DEEP.delete('orders')
  }
})

test('a call of a method there is not is ended no-such-method with the names there are, and runs nothing', async () => {
  await withSteps({ a: () => 1, c: () => 2 }, async (line, m) => {
    assert.deepEqual((await on(line, m, 0, 'b')).map(asked), [[22, 'a, c']])
  })
})
