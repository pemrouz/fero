// world/pins.ts (the recorder's R6): its counts on bytes made by hand, its bars on counts made by
// hand, and a small `still` run, whole, with each listener: the bars hold on it, and a late
// listener's two views are marked.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { type ServerCount, bars, countServer, holdsAsk, isPointed, lost, phase, readArgv, restBytes } from '../pins.ts'
import { readArgs } from '../options.ts'
import { Runner } from '../runner.ts'
import { type ServerTrace } from '../tape.ts'
import { loadModule, modulePath } from '../wasm.ts'

const frame = (verb: number): Uint8Array => {
  const b = new Uint8Array(4 + 12 + 6)
  b[4] = 0xf5
  b[16] = verb
  return b
}

test('a frame holds an ASK when one of its messages has the ASK verb', () => {
  assert.equal(holdsAsk(frame(0x20)), true)
  assert.equal(holdsAsk(frame(0x21)), false)
})

test('a frame in its pointer form is read after its list, its APPENDs walked by their entries (H4c)', () => {
  // Link 3 with bit 31, a list of two rows (40, then a step of 3), then a frame of an APPEND of two
  // type 1 entries, their batches left out, then an ASK.
  const head = [0xf5, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
  const append = [0x12, 0, 200, 0, 0, 0, ...new Array<number>(66).fill(0), 2, ...new Array<number>(8).fill(0), 1, ...new Array<number>(8).fill(0), 1]
  const body = (verb: number): Uint8Array => Uint8Array.from([3, 0, 0, 0x80, 2, 40, 0, 0, 0, 0, 0, 0, 0, 3, ...head, ...append, verb, 0, 0, 0, 0, 0])
  assert.equal(holdsAsk(body(0x20)), true)
  assert.equal(holdsAsk(body(0x21)), false)
  assert.equal(isPointed(body(0x21)), true)
  assert.equal(isPointed(frame(0x21)), false)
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
