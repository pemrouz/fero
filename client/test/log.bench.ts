// The log reader's loop, timed (spec/LOG.md's "How", pick 11): one `DELTA` of 1,000 records of
// a row in one run, read by a `for await` loop of `changes()` on the row, and the same on a field
// of the row, where the client folds each record into the row it keeps to give the field's value
// (log-reader.7). Each round's frame is made before; what is timed is its `deliver()` and the
// loop's 1,000 `next()`s that take its entries, and a line gives the microseconds an entry.
//
//   node --experimental-strip-types client/test/log.bench.ts
//
// A fresh process, warmed by 20 rounds of each, then five runs of 20 rounds; a line gives each
// run's microseconds an entry and the middle of the five. Not a pin: a reading taken before a
// change and after it, on the same box, to see what the change costs.
import { Writer } from '../src/codec/num.ts'
import { LOG_READ } from '../src/codec/flow.ts'
import { type LogRecord } from '../src/codec/record.ts'
import { Script, frameOf, opened, settle, type Any, type ServerSub } from './script.ts'
import { K, change, slot } from './reading.ts'
import { type DeltaOut, putDelta } from './server-half.ts'

const WARM = 20
const RUNS = 5
const ROUNDS = 20
const N = 1000

let sink = 0

/** Five runs of `ROUNDS` rounds each after a warm-up: each run's µs an entry. */
const runs = async (one: () => Promise<number>): Promise<number[]> => {
  for (let i = 0; i < WARM; i++) await one()
  const out: number[] = []
  for (let r = 0; r < RUNS; r++) {
    let t = 0
    for (let i = 0; i < ROUNDS; i++) t += await one()
    out.push(t / ROUNDS / N)
  }
  return out
}

const line = (name: string, us: number[]): void => {
  const mid = [...us].sort((a, b) => a - b)[us.length >> 1] as number
  console.log(`${name}: middle ${mid.toFixed(3)} µs an entry; runs ${us.map((x) => x.toFixed(3)).join(', ')}`)
}

/** A reader of `lens` placed at sequence 1 of `K`'s slot, its SNAP in; and the record maker. */
const placed = async (s: Script, lens: Any, row: boolean): Promise<{ it: AsyncIterator<Any>, ss: ServerSub }> => {
  const r = lens.changes()
  const it = r[Symbol.asyncIterator]() as AsyncIterator<Any>
  await settle()
  const ss = s.subs.filter((x) => x.sub.selector === LOG_READ).at(-1) as ServerSub
  s.snap(ss.link, { sub: ss.sub.sub, first: true, last: true, place: [{ slot: slot(K), at: { epoch: 0, seq: 1 } }], rows: row ? [{ key: [K], version: { epoch: 0, seq: 1 }, value: { n: 0, s: 'a row of the bench' } }] : [] })
  s.flush()
  await settle()
  return { it, ss }
}

/** Rounds of one DELTA of `N` records made by `rec`, each round's frame delivered and its entries taken. */
const rounds = (s: Script, it: AsyncIterator<Any>, ss: ServerSub, rec: (seq: number, round: number) => LogRecord) => {
  let seq = 1
  let round = 0
  return async (): Promise<number> => {
    round++
    const records: LogRecord[] = []
    for (let i = 0; i < N; i++) records.push(rec(++seq, round))
    const d: DeltaOut = { sub: ss.sub.sub, touched: [{ slot: slot(K), at: { epoch: 0, seq } }], runs: [{ timeStep: 1, records }] }
    const w = new Writer(1 << 16)
    putDelta(w, d)
    const frame = frameOf(w.copy())
    const t0 = performance.now()
    s.client.deliver(ss.link, frame)
    for (let i = 0; i < N; i++) {
      const r = await it.next()
      if (r.done === true) throw new Error('the reader ended')
      sink += r.value.value === undefined ? 0 : 1
    }
    const us = (performance.now() - t0) * 1000
    s.pump()
    return us
  }
}

// ---- A row's reader: each record the whole row ----
{
  const s = new Script()
  const f: Any = await opened(s)
  s.auto.subs = false
  const { it, ss } = await placed(s, f.data[K], false)
  s.drive = false
  line(`a row's reader, ${N} whole-row records a DELTA`, await runs(rounds(s, it, ss, (seq, round) => change(K, seq, { n: round, s: 'a row of the bench' }))))
  if (s.faults.length > 0) throw new Error(`faults: ${String(s.faults[0])}`)
}

// ---- A field's reader below the row: each record a write of the field ----
{
  const s = new Script()
  const f: Any = await opened(s)
  s.auto.subs = false
  const { it, ss } = await placed(s, f.data[K].n, true)
  s.drive = false
  line(`a field's reader below the row, ${N} field records a DELTA`, await runs(rounds(s, it, ss, (seq) => change(K, seq, seq, ['n']))))
  if (s.faults.length > 0) throw new Error(`faults: ${String(s.faults[0])}`)
}

console.log(`(${sink} values seen)`)
