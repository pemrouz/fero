// A saved call run again with an app's own file (debug/DESIGN.md 2.4, 5 bars 2, 3 and 5): the same
// with the code it ran with; with a changed one the first thing that differs, and what it comes to;
// and nothing outside.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import dgram from 'node:dgram'
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import net, { type AddressInfo } from 'node:net'
import { once } from 'node:events'
import os from 'node:os'
import path from 'node:path'
import '../../server/test/solo.ts'
import { type Ran, again } from '../again.ts'
import type { Did } from '../cut.ts'
import { fileOf, textOf } from '../file.ts'
import type { Saved } from '../saved.ts'

const dir = mkdtempSync(path.join(os.tmpdir(), 'fero-again-'))
after(() => { rmSync(dir, { recursive: true }) })
const write = (name: string, text: string): string => {
  const file = path.join(dir, name)
  writeFileSync(file, text)
  return file
}

const CALL = write('pay-o12.case', `{
  "fero": "a saved call", "form": 1, "table": "orders", "row": ["o12"], "method": "pay", "arg": { "amount": 2 },
  "steps": [[{ "set": ["o12"], "value": { "paid": 2 } }, { "returned": "paid" }]]
}
`)

let n = 0
/** An app's file whose `pay` runs `body` and then does what the recorded one did. */
const app = (body: string, paid = 'arg.amount'): string => write(`app-${++n}.ts`, `
import { fero } from ${JSON.stringify(new URL('../../server/index.ts', import.meta.url).href)}
import net from 'node:net'
import fs from 'node:fs'
import dgram from 'node:dgram'
import { lookup } from 'node:dns/promises'
import { spawn } from 'node:child_process'
net.createServer().listen(80)
const stock = await fero('stock', { server: true })
void stock.set(['tea'], { left: 5 })
await fero('orders', { server: true, methods: { pay: { at: 'row', async run(arg: { amount: number }, ctx: any) {
  ${body}
  ctx.at.set({ paid: ${paid} })
  return 'paid'
} } } })
throw new Error('the file goes no further than the open of the call\\'s table')
void [net, fs, dgram, lookup, spawn]
`)

test('a call does the same with the code it ran with', async () => {
  assert.deepEqual(await again(CALL, app('')), { differs: null, now: null, lacks: [], reached: [], threw: null, repeats: true, printed: '' })
  // What it waits for in its own process is no difference.
  assert.equal((await again(CALL, app('await new Promise((ok) => setTimeout(ok, 30))'))).differs, null)
})

test('what the code prints is told once, in its order, whether the call does the same or not', async () => {
  const says = "console.log('pays', { by: arg.amount }); console.error('then'); process.stdout.write(Buffer.from('ends\\n'))"
  for (const paid of ['arg.amount', '3']) assert.equal((await again(CALL, app(says, paid))).printed, 'pays { by: 2 }\nthen\nends\n')
  const loud = write('loud.ts', `console.log('loads')\n${readFileSync(app(says), 'utf8')}`)
  assert.equal((await again(CALL, loud)).printed, 'loads\npays { by: 2 }\nthen\nends\n')
})

/** What a call wrote and how it ended, by its last question. */
const came = (now: Ran['now']): unknown => {
  const q = now?.turns.flatMap((t) => t.did).findLast((d) => d.kind === 'question')?.question
  return q && { end: q.end, writes: q.writes.map((w) => [w.change.rows, w.change.path, w.change.value]) }
}

test('a change shows as what the call did then and does now, to its end', async () => {
  const { differs, repeats, now, lacks } = await again(CALL, app('', 'arg.amount + 1'))
  const paid = (x: Did | null | undefined): unknown => (x?.kind === 'question' ? x.question.writes[0]?.change.value : null)
  assert.deepEqual([differs?.what, paid(differs?.then), paid(differs?.now), repeats], ['question 1: its write 1', { paid: 2 }, { paid: 3 }, true])
  assert.deepEqual(came(now), { end: { code: 0, value: 'paid' }, writes: [[['o12'], [], { paid: 3 }]] })
  assert.deepEqual(lacks, [])
  // One that draws its own number does another thing each time.
  assert.equal((await again(CALL, app('', 'Math.random()'))).repeats, false)
})

/** A call that read a row: all of it that the worlds below begin with. */
const READ = write('read-tea.case', `{
  "fero": "a saved call", "form": 1, "table": "orders", "row": ["tea"], "method": "take", "arg": 4, "time": "2023-11-14T22:13:20.000Z",
  "steps": [{ "read": ["tea"], "value": { "left": 5, "of": 9 }, "version": "17" }, { "done": true }]
}
`)
const taking = (body: string): string => write(`take-${++n}.ts`, `
import { fero, op } from ${JSON.stringify(new URL('../../server/index.ts', import.meta.url).href)}
await fero('orders', { server: true, check: (next: any) => next.left >= 0 || 'none left', methods: { take: { at: 'row', async run(amount: number, ctx: any) {
  const { left } = await ctx.at.get()
  ${body}
} } } })
`)

test('changed code runs on over the rows the call read, judged as they would be live', async () => {
  // What a world records is a call as any other: it is kept, and runs again the same.
  const first = await again(READ, taking('ctx.at.left.set(left - amount)'))
  const TAKE = write('take-tea.case', textOf(fileOf(first.now as Saved)))
  assert.equal((await again(TAKE, taking('ctx.at.left.set(left - amount)'))).differs, null)
  // It writes another thing, goes on, and reads what it wrote: none of it is on the recording.
  const more = await again(TAKE, taking('ctx.at.left.set(op.incr(-amount)); ctx.at.by.set(\'ann\'); const { left: now, by } = await ctx.at.get(); return `${by} left ${now}`'))
  assert.deepEqual([more.differs?.what, came(more.now), more.lacks], ['question 2: its write 1', { end: { code: 0, value: 'ann left 1' }, writes: [[['tea'], ['left'], -4], [['tea'], ['by'], 'ann']] }, []])
  // The check refuses what the change would leave.
  const over = await again(TAKE, taking('ctx.at.left.set(left - 2 * amount)'))
  assert.deepEqual(came(over.now), { end: { code: 52, value: 'none left' }, writes: [] })
})

// What a handler on the root reads is its server's own copy, and its writes are asks of their own.
const moving = (more: string): string => write(`move-${++n}.ts`, `
import { fero } from ${JSON.stringify(new URL('../../server/index.ts', import.meta.url).href)}
await fero('orders', { server: true, methods: {
  move: async ([from, to]: string[], ctx: any) => {
    const { left } = await ctx.data[from].get()
    ${more}
    await ctx.data[to].set({ left })
    return (await ctx.data[to].get()).left
  },
  take: { at: 'row', async run(n: number, ctx: any) { ctx.at.set({ left: ((await ctx.at.get())?.left ?? 100) - n }) } },
} })
`)
/** The asks that a call on the root made, and its end. */
const asked = (now: Ran['now']): unknown => now?.turns.flatMap((t) => t.did).map((d) => (d.kind === 'end' ? d.end.value
  : d.kind !== 'ask' ? d : d.ask.call ? [d.ask.rows, d.ask.call.method, d.ask.call.arg] : d.ask.item?.kind === 'write' && [d.ask.item.write.change.rows, d.ask.item.write.change.value]))

test('a method on the root runs on too, and each of its own asks is answered', async () => {
  const first = await again(write('root.case', `{
  "fero": "a saved call", "form": 1, "table": "orders", "method": "move", "arg": ["tea", "milk"],
  "time": "2023-11-14T22:13:20.000Z", "steps": [{ "read": ["tea"], "value": { "left": 5 }, "version": "17" }]
}
`), moving(''))
  assert.deepEqual([asked(first.now), first.lacks], [[[['milk'], { left: 5 }], 5], []])
  const ROOT = write('move-tea.case', textOf(fileOf(first.now as Saved)))
  assert.equal((await again(ROOT, moving(''))).differs, null)
  // A call of another method runs too, on the row as the saved call read it.
  const calls = await again(ROOT, moving('await ctx.data[from].take(2)'))
  assert.deepEqual([calls.differs?.what, asked(calls.now), calls.lacks], ['own ask 1: its kind', [[['tea'], 'take', 2], [['milk'], { left: 5 }], 5], []])
  // What the saved call wrote itself was not there before it: only the later read found it.
  const early = await again(ROOT, moving('if (await ctx.data[to].get()) throw new Error(\'there\'); await ctx.data.coffee.take(1)'))
  assert.deepEqual([asked(early.now), early.lacks], [[[['coffee'], 'take', 1], [['milk'], { left: 5 }], 5], [['milk'], ['coffee']]])
})

test('a file that does not load says where it goes wrong', async () => {
  write('part.ts', 'export const a = 1\nconst b = (\n')
  const says = (name: string, text: string): Promise<unknown> => again(CALL, write(name, text)).then(() => null, (e: Error) => e.message.replaceAll(dir, ''))
  assert.deepEqual(await Promise.all([says('wrong.ts', "import './part.ts'\n"), says('throws.ts', '\nthrow new Error(\'no key\')\n'), says('bare.ts', 'throw 7\n')]), [
    '/wrong.ts threw before it opened orders: Expression expected, at /part.ts:2', '/throws.ts threw before it opened orders: no key, at /throws.ts:2:7', '/bare.ts threw before it opened orders: 7',
  ])
})

/** What a file whose one method `pay` is `pay` makes of a call on o12 with these `steps`, or on the root. */
const paying = async (steps: string, pay: string, on = '"row": ["o12"], '): Promise<Ran> => again(
  write(`paying-${++n}.case`, `{ "fero": "a saved call", "form": 1, "table": "orders", ${on}"method": "pay", "steps": [${steps}] }`),
  write(`paying-${n}.ts`, `import { fero } from ${JSON.stringify(new URL('../../server/index.ts', import.meta.url).href)}
import { op } from ${JSON.stringify(new URL('../../client/src/op.ts', import.meta.url).href)}
await fero('orders', { server: true, methods: { pay: ${on === '' ? '' : "{ at: 'row', run: "}async (_: unknown, { at, data }: any) => { ${pay} }${on === '' ? '' : ' }'} } })
void op`))

test('a row that a call wrote in, and did not read, was there', async () => {
  const paid = '{ "set": ["o12"], "path": ["paid"], "value": true }', wrote = [['o12'], ['paid'], true]
  const now = (r: Ran): unknown => [came(r.now), r.lacks], done = (...writes: unknown[]): object => ({ end: { code: 0, value: undefined }, writes: [wrote, ...writes] })
  const pays = (pay: string): Promise<unknown> => paying(`[${paid}, { "done": true }]`, `at.paid.set(true); ${pay}`).then(now)
  // What else was in it the file does not say, so what goes by that is named; what goes by the call's own write is not.
  assert.deepEqual(await Promise.all(['at.points.set(4)', 'at.points.set(op.incr(4))', "at.to.city.set('Rome')", 'await at.paid.get()', 'await at.get()'].map(pays)), [
    [done([['o12'], ['points'], 4]), []],
    [done([['o12'], ['points'], 4]), [['o12', 'points']]],
    [{ end: { code: 16, value: '' }, writes: [] }, [['o12', 'to']]],
    [done(), []],
    [done(), [['o12']]],
  ])
  // So is a row it did not write then, and not one it writes whole.
  const root = (pay: string): Promise<Ran> => paying(`{ "set": ["o12"], "path": ["to", "city"], "value": "Rome", "version": "14" }, { "done": true }`, `await data.o12.to.city.set('Rome'); ${pay}`, '')
  const more = await root("await data.o12.to.zip.set('00100'); await data.o12.paid.set(true); await data.o13.set({ n: 1 }); await data.o13.n.set(2)")
  assert.deepEqual([asked(more.now), more.lacks], [[[['o12'], 'Rome'], [['o12'], '00100'], [['o12'], true], [['o13'], { n: 1 }], [['o13'], 2], undefined], []])
  const other = await root('await data.o14.paid.set(true)')
  assert.deepEqual([other.now?.turns.at(-1)?.did, other.lacks], [[{ kind: 'end', end: { link: 1, ask: 1, code: 15, value: '', places: null } }], [['o14']]])
  // One that was refused since no row was there says so.
  const none = await paying(`[{ "set": ["o12"], "path": ["paid"], "value": true, "refused": "absent-row" }], { "refused": "absent-row" }`, 'await at.points.set(4)')
  assert.deepEqual([came(none.now), none.lacks], [{ end: { code: 15, value: '' }, writes: [] }, []])
})

test('a row in a room is there as it was read', async () => {
  const ROOM = write('room.case', `{
  "fero": "a saved call", "form": 1, "table": "chat", "rows": "grouped", "row": ["den", "m1"], "method": "edit", "arg": "hi", "time": "2023-11-14T22:13:20.000Z",
  "steps": [{ "read": ["den", "m1"], "path": ["text"], "value": "ho", "version": "17" }, { "done": true }]
}
`)
  const { now, lacks } = await again(ROOM, write('room.ts', `
import { fero } from ${JSON.stringify(new URL('../../server/index.ts', import.meta.url).href)}
await fero('chat', { server: true, rows: 'grouped', methods: { edit: { at: 'row', async run(text: string, ctx: any) {
  const { text: was, by } = await ctx.at.get()
  ctx.at.set({ text, was, by: by ?? null })
} } } })
`))
  // It had read the row's text alone.
  assert.deepEqual([came(now), lacks], [{ end: { code: 0, value: undefined }, writes: [[['den', 'm1'], [], { text: 'hi', was: 'ho', by: null }]] }, [['den', 'm1']]])
})

test('a call run again reaches nothing outside', async () => {
  const heard: string[] = []
  const server = net.createServer(() => { heard.push('a connection') }).listen(0, '127.0.0.1')
  const packets = dgram.createSocket('udp4').on('message', () => { heard.push('a packet') }).bind(0, '127.0.0.1')
  await Promise.all([once(server, 'listening'), once(packets, 'listening')])
  const { port } = server.address() as AddressInfo, udp = packets.address().port, file = path.join(dir, 'written')
  try {
    for (const [body, to] of [
      [`await fetch('http://127.0.0.1:${port}/card')`, `connects to 127.0.0.1:${port}`],
      [`await new Promise((ok, no) => { net.connect(${port}, '127.0.0.1', ok).on('error', no) })`, `connects to 127.0.0.1:${port}`],
      [`dgram.createSocket('udp4').send('x', ${udp}, '127.0.0.1')`, `sends a packet to 127.0.0.1:${udp}`],
      ['await lookup(\'shop.example.com\')', 'looks up shop.example.com'],
      ['spawn(\'touch\', [\'x\'])', 'starts touch'],
      [`fs.writeFileSync(${JSON.stringify(file)}, 'x')`, `writes ${file}`],
    ] as const) {
      const ran = await again(CALL, app(body))
      assert.deepEqual(ran.reached, [to])
      assert.equal(ran.differs?.what, 'question 1: its end', body)
      // A handler that goes on without it is held to what it then does.
      assert.deepEqual(await again(CALL, app(`try { ${body} } catch {}`)), { differs: null, now: null, lacks: [], reached: to.startsWith('writes') ? [] : [to], threw: null, repeats: true, printed: '' })
    }
  } finally {
    server.close()
    packets.close()
  }
  assert.deepEqual(heard, [])
  assert.ok(!existsSync(file))
})

test('a throw that nothing catches is named with its place, as the call did and as changed code does', async () => {
  for (const body of ['setTimeout(() => { throw new Error(\'no van\') }, 5)', 'void Promise.reject(new Error(\'no van\'))']) for (const paid of ['arg.amount', '1']) {
    const file = app(body, paid), { differs, now, threw } = await again(CALL, file)
    assert.equal(differs === null, paid !== '1')
    assert.equal(now === null, paid !== '1')
    assert.match(threw ?? '', new RegExp(`^Error: no van\\n    at .*${path.basename(file)}:12:`))
    assert.doesNotMatch(threw ?? '', /node:/)
  }
  // What only a run that reaches nothing outside throws ends no server.
  for (const [body, to] of [
    ['void fetch(\'http://127.0.0.1:80/van\')', 'connects to 127.0.0.1:80'],
    [`setTimeout(() => { fs.writeFileSync(${JSON.stringify(path.join(dir, 'van'))}, '') }, 5)`, `writes ${path.join(dir, 'van')}`],
  ] as const) {
    const { reached, threw } = await again(CALL, app(body))
    assert.deepEqual([reached, threw], [[to], null])
  }
})

test('a file that gives the call no code says why', async () => {
  const fero = `import { fero } from ${JSON.stringify(new URL('../../server/index.ts', import.meta.url).href)}\n`
  for (const [text, why] of [
    [`${fero}await fero('stock', { server: true })`, /opens no server of orders; it opened stock$/],
    ['throw new Error(\'no key\')', /threw before it opened orders: no key, at .*:1:7$/],
    [`${fero}await fero('orders', { server: true, rows: 'grouped' })`, /opens orders with other rows than the call had/],
    [`${fero}await fero('orders', { server: true, methods: 5 })`, /methods that is not an object/],
    ['process.exit(3)', /ended its process, with 3, before the call had run$/],
  ] as const) await assert.rejects(again(CALL, write(`none-${++n}.ts`, text)), why)
  // One that lacks the method is refused as its server would.
  assert.equal((await again(CALL, write('bare.ts', `${fero}await fero('orders', { server: true })`))).differs?.what, 'question 1: its end')
  await assert.rejects(again(write('not.case', '{}'), app('')), /not a saved call/)
})
