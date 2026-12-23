// world/pins.ts (the recorder's R6): its counts on bytes made by hand, its bars on counts made by
// hand, and a small `still` run, whole, with each listener: the bars hold on it, and a late
// listener's two views are marked.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { type Message, ANSWER, ASK, beginFrame, putMessage, sealFrame } from '../../client/src/codec/frame.ts'
import { Writer } from '../../client/src/codec/num.ts'
import { type ServerCount, bars, countServer, lost, phase, readArgv, restBytes } from '../pins.ts'
import { readArgs } from '../options.ts'
import { Runner } from '../runner.ts'
import { type ServerTrace, HEADER } from '../tape.ts'
import { loadModule, modulePath } from '../wasm.ts'

/** The kind one event counts as, alone on a tape: `kind`, its varint length and `body`. */
const kindOf = (kind: 1 | 25, body: readonly number[]): string => {
  const w = new Writer()
  w.raw(new Uint8Array(HEADER))
  w.u8(kind)
  w.varint(body.length)
  w.raw(Uint8Array.from(body))
  return [...countServer({ tapes: [[w.bytes()]], journal: new Uint8Array(0) }).kinds.keys()].join()
}
const u32 = (n: number): number[] => [n & 255, (n >> 8) & 255, (n >> 16) & 255, n >>> 24]
/** A message whose body is `len` bytes on the wire and `body` on the tape. */
const message = (verb: number, flags: number, body: readonly number[], len = body.length): number[] => [verb, flags, ...u32(len), ...body]
const ask = message(ASK, 0, [1, 2, 3]), answer = message(ANSWER, 0, [1, 2, 3])
/** An `APPEND` of one entry: its batch of `batch` left out, and there. */
const APPEND = 0x12, CONTEXT = 1 << 4
const entry = [...new Array<number>(66).fill(0), 1, ...new Array<number>(8).fill(0), 1]
const without = (batch: readonly number[]): number[] => message(APPEND, 0, entry, entry.length + batch.length)
const within = (batch: readonly number[]): number[] => message(APPEND, 0, [...entry, ...batch])
/** A heartbeat with a context. */
const beat = (context: readonly number[]): number[] => message(APPEND, CONTEXT, [...new Array<number>(66).fill(0), 0, context.length, ...context])
/** A link, with bit 31 for the pointer form; the form's list of two rows (40, then a step of 3); and a frame's head, which a member link's frame is not held to. */
const LINK = u32(3), POINTED = u32(2 ** 31 + 3), ROWS = [2, 40, 0, 0, 0, 0, 0, 0, 0, 3], HEAD = new Array<number>(12).fill(0)
/** Bytes a walk that lost its place reads as a message that ends far past the frame. */
const LONG = new Array<number>(10).fill(0xff)

test('a frame event counts as an ask, else as pointed, else as the rest', () => {
  const whole = (m: Message): number[] => {
    const w = new Writer()
    beginFrame(w)
    putMessage(w, m)
    sealFrame(w)
    return [...LINK, ...w.bytes()]
  }
  assert.equal(kindOf(1, whole({ verb: ASK, flags: 0, body: Uint8Array.of(1) })), '1 ask')
  assert.equal(kindOf(1, whole({ verb: ANSWER, flags: 0, body: Uint8Array.of(1) })), '1 other')
  // An `APPEND` whose batch is there is walked by its length.
  assert.equal(kindOf(1, [...LINK, ...HEAD, ...within(ask), ...answer]), '1 other')
  assert.equal(kindOf(1, [...LINK, ...HEAD, ...within(LONG), ...ask]), '1 ask')
})

test('a frame in its pointer form is read after its list of rows, each APPEND walked by its entries and its context', () => {
  const body = (...ms: number[][]): number[] => [...POINTED, ...ROWS, ...HEAD, ...ms.flat()]
  assert.equal(kindOf(1, body(without(LONG), ask)), '1 ask')
  assert.equal(kindOf(1, body(without(LONG), answer)), '1 pointed')
  assert.equal(kindOf(1, body(without(LONG), beat(LONG), ask)), '1 ask')
  // Its length and its first five bytes read as an empty message's head, and an `ASK` after it.
  assert.equal(kindOf(1, body(without(LONG), beat([0, ...u32(0), ...ask]), answer)), '1 pointed')
})

test('a frame taken in part keeps the batches of the APPENDs not on its list, which are walked by their length', () => {
  const part = (link: number[], list: number[], ...ms: number[][]): number[] => [...link, list.length, ...list, ...(link === POINTED ? ROWS : []), ...HEAD, ...ms.flat()]
  // The `APPEND` at place 0 is listed, so its batch is left out; the one at place 1 is not.
  assert.equal(kindOf(25, part(POINTED, [0], without(LONG), within(LONG), ask)), '25 ask')
  assert.equal(kindOf(25, part(POINTED, [0], without(LONG), within(ask), answer)), '25 pointed')
  // An ask counts whichever thread takes it: the event holds its bytes.
  assert.equal(kindOf(25, part(LINK, [0], answer, ask)), '25 ask')
  assert.equal(kindOf(25, part(LINK, [0], answer, answer)), '25 other')
})

const server = (over: Partial<ServerCount> = {}): ServerCount => ({
  tape: 700, journal: 800, rows: 10, inputs: 50, digests: 50,
  kinds: new Map([['1 ask', { n: 5, bytes: 400 }], ['21', { n: 10, bytes: 340 }], ['3', { n: 35, bytes: 260 }]]), ...over,
})

test('the bars read what the page fixed', () => {
  const a = [server(), server()]
  const same = bars(a, [server(), server()])
  assert.ok(same.every((b) => b.met), same.map((b) => `${b.name} ${b.text}`).join('\n'))
  // The rest of a tape grows by 3 bytes an input: B2 misses; a kind 21 event grows by a byte: B1 misses.
  const grown = bars(a, [server({ tape: 700 + 150 }), server()])
  assert.equal(grown.find((b) => b.name === 'B2')?.met, false)
  const fat = bars(a, [server({ kinds: new Map([['21', { n: 10, bytes: 350 }]]) }), server()])
  assert.equal(fat.find((b) => b.name === 'B1')?.met, false)
  // Under `Inside` (spec/SHELL.md 5.1) a boot piece holds rows by reference too.
  const inside = (bytes: number): ServerCount => server({ kinds: new Map([['6', { n: 2, bytes }], ['21', { n: 8, bytes: 280 }]]) })
  assert.equal(bars([inside(60)], [inside(60)]).find((b) => b.name === 'B1')?.met, true)
  assert.equal(bars([inside(60)], [inside(80)]).find((b) => b.name === 'B1')?.met, false)
  // B3 (V5-61): the ask frames and the journal together at most twice the journal, over the servers together:
  // the bytes that grow with the values. The tape's other bytes are B2's, and only recorded here.
  assert.equal(bars(a, a).find((b) => b.name === 'B3 small')?.met, true)
  assert.equal(bars([server({ tape: 5000 })], [server()]).find((b) => b.name === 'B3 small')?.met, true, 'a tape that is large by its fixed part alone is no miss')
  assert.equal(bars([server({ kinds: new Map([['1 ask', { n: 5, bytes: 900 }]]) })], [server()]).find((b) => b.name === 'B3 small')?.met, false, 'ask frames past the journal are')
  assert.match(bars(a, a).find((b) => b.name === 'B3 small')?.text ?? '', /tape plus journal 1\.88 times the journal/, 'the old ratio is still printed')
  // B4: a digest short of an input.
  assert.equal(bars(a, [server({ digests: 49 }), server()]).find((b) => b.name === 'B4 big')?.met, false)
  assert.equal(restBytes(server()), 300)
})

test('a bar met with no listener and lost with one is named', () => {
  const ok = bars([server()], [server()])
  const bad = bars([server()], [server({ tape: 850 })])
  assert.deepEqual(lost(ok, bad), ['B2'])
  assert.deepEqual(lost(ok, ok), [])
})

test('a kept reading is one\'s or group\'s: shared threads write over neither', () => {
  for (const threads of ['one', 'group']) assert.equal(readArgv(['--threads', threads, '--write']).threads, threads)
  assert.throws(() => readArgv(['--threads', 'shared2', '--write']), /^Error: --write keeps a reading under one or group, not shared2$/)
  assert.equal(readArgv(['--threads', 'shared2']).write, false)
})

test('a small still run reads the same at two sizes, with each listener', async () => {
  const module = loadModule(modulePath())
  const sizes = [20, 1000]
  const traces = new Map<string, ServerTrace[]>()
  for (const listen of ['none', 'early', 'late']) {
    for (const bytes of sizes) {
      const r = new Runner(module, readArgs(['--config', 'still', '--sets', '200', '--rows', '10', '--bytes', String(bytes), '--listen', listen], {}))
      try {
        await r.load()
        const line = await r.seed('still', 1)
        assert.match(line, /^still 1 /)
        traces.set(`${listen} ${bytes}`, r.tapes.trace as ServerTrace[])
        if (listen === 'late') {
          const p = r.pins
          assert.ok(p !== null && p.first !== null && p.second !== null && p.before < p.first && p.first < p.second)
          const first = phase((r.tapes.trace as ServerTrace[])[0] as ServerTrace, p.before, p.first)
          assert.ok(first.calls > 0 && first.byKind.has('13'), 'the first picture reads')
        }
      } finally {
        r.close()
      }
    }
  }
  for (const listen of ['none', 'early', 'late']) {
    const [a, b] = sizes.map((s) => (traces.get(`${listen} ${s}`) as ServerTrace[]).map(countServer))
    const bs = bars(a as ServerCount[], b as ServerCount[])
    for (const x of bs.filter((y) => !y.name.startsWith('B3'))) assert.ok(x.met, `${listen}: ${x.name}: ${x.text}`)
  }
})
