// The client's fold of a frame, timed (spec/SURFACE.md 5.19 pick 6, "the free"): one frame of
// 1,000 `DELTA`s on a live whole, each one run of one record, with a callback on the root; and
// one `SNAP` of 10,000 rows, the first picture of a fresh subscription, and the same picture on
// a live one, the skip's (pick 5), which a client before it refuses. Only `deliver()` is timed:
// the frames are made before, and the drains after.
//
//   node --experimental-strip-types client/test/fold.bench.ts
//
// A fresh process, warmed by 20 frames of each, then five runs of 20 frames; a line gives each
// run's microseconds a frame and the middle of the five. Not a pin: a reading taken before a
// change and after it, on the same box, to see what the change costs.
import { Writer } from '../src/codec/num.ts'
import { slotOfText } from '../src/codec/slot.ts'
import { Script, frameOf, groupOfSlot, opened, settle, type Any, type ServerSub } from './script.ts'
import { change, placeOf } from './reading.ts'
import { type DeltaOut, putDelta, putSnap } from './server-half.ts'

const WARM = 20
const RUNS = 5
const FRAMES = 20

/** The first `n` keys `k0`, `k1`, ... of group 0. */
const keys0 = (n: number): string[] => {
  const out: string[] = []
  for (let i = 0; out.length < n; i++) if (groupOfSlot(slotOfText(`k${i}`)) === 0) out.push(`k${i}`)
  return out
}

let sink = 0
const timed = (f: () => void): number => {
  const t0 = performance.now()
  f()
  return (performance.now() - t0) * 1000
}

/** Five runs of `frames` frames each after a warm-up: each run's µs a frame. */
const runs = async (one: () => Promise<number>): Promise<number[]> => {
  for (let i = 0; i < WARM; i++) await one()
  const out: number[] = []
  for (let r = 0; r < RUNS; r++) {
    let t = 0
    for (let i = 0; i < FRAMES; i++) t += await one()
    out.push(t / FRAMES)
  }
  return out
}

const line = (name: string, us: number[]): void => {
  const mid = [...us].sort((a, b) => a - b)[us.length >> 1] as number
  console.log(`${name}: middle ${mid.toFixed(0)} µs a frame; runs ${us.map((x) => x.toFixed(0)).join(', ')}`)
}

/** The live whole subscription of group `g`, the latest. */
const wholeOf = (s: Script, g: number): ServerSub => s.subs.filter((x) => x.sub.selector === 1 && x.sub.group === g && !x.ended).at(-1) as ServerSub

// ---- 1,000 DELTAs in one frame ----
{
  const s = new Script()
  const f: Any = await opened(s)
  s.auto.deltas = false
  const h = f.data.connect((_v: unknown, c: Any) => { sink += c.diff.length })
  await h.ready
  await settle()
  s.drive = false
  const keys = keys0(1000)
  const seq = new Map<number, number>()
  const ss = wholeOf(s, 0)
  let round = 0
  let entry = 0
  const one = async (): Promise<number> => {
    round++
    const w = new Writer(1 << 16)
    for (const k of keys) {
      const sl = slotOfText(k)
      const n = (seq.get(sl) ?? 0) + 1
      seq.set(sl, n)
      const d: DeltaOut = { sub: ss.sub.sub, touched: [{ slot: sl, at: { epoch: 0, seq: n } }], whole: true, runs: [{ timeStep: 1, index: ++entry, records: [change(k, n, { n: round, s: 'a row of the bench' })] }] }
      putDelta(w, d)
    }
    const frame = frameOf(w.copy())
    const us = timed(() => { s.client.deliver(ss.link, frame) })
    s.pump()
    return us
  }
  line('1,000 DELTAs, a frame', await runs(one))
  if (s.faults.length > 0) throw new Error(`faults: ${String(s.faults[0])}`)
}

// ---- A SNAP of 10,000 rows: a fresh subscription's first picture, and a live one's ----
{
  const s = new Script()
  const f: Any = await opened(s)
  s.auto.subs = false
  const keys = keys0(10_000)
  /** Group 0's picture on `ss`, every row and every slot of its keys at sequence `seq`. */
  const snapFor = (ss: ServerSub, seq: number): Uint8Array => {
    const w = new Writer(1 << 20)
    const place = placeOf(s, 0, Object.fromEntries(keys.map((k) => [slotOfText(k), seq])))
    putSnap(w, { sub: ss.sub.sub, first: true, last: true, place, at: { epoch: 0, index: seq, count: 1 }, rows: keys.map((k) => ({ key: [k], version: { epoch: 0, seq }, value: { n: seq } })) })
    return frameOf(w.copy())
  }
  /** A connect, group 1's picture in, empty; group 0's waits. */
  const connect = async (): Promise<{ h: Any, g0: ServerSub }> => {
    const h = f.data.connect((_v: unknown, c: Any) => { sink += c.diff.length })
    await settle()
    const g1 = wholeOf(s, 1)
    s.snap(g1.link, { sub: g1.sub.sub, first: true, last: true, place: placeOf(s, 1), rows: [] })
    s.flush()
    return { h, g0: wholeOf(s, 0) }
  }
  // Each round a connect and its first picture, at sequence 1, so none is behind this process's floor.
  const first = async (): Promise<number> => {
    const { h, g0 } = await connect()
    const frame = snapFor(g0, 1)
    const us = timed(() => { s.client.deliver(g0.link, frame) })
    await settle()
    h.disconnect()
    await settle()
    return us
  }
  line('a SNAP of 10,000 rows, a first picture', await runs(first))
  // The skip's picture (pick 5): on the live subscription, each round every row at a newer version.
  const live = await (async () => {
    const { h, g0 } = await connect()
    s.client.deliver(g0.link, snapFor(g0, 1))
    await settle()
    let seq = 1
    const one = async (): Promise<number> => {
      const frame = snapFor(g0, ++seq)
      const us = timed(() => { s.client.deliver(g0.link, frame) })
      await settle()
      return us
    }
    try {
      return await runs(one)
    } finally {
      h.disconnect()
    }
  })()
  if (s.faults.length === 0) line('a SNAP of 10,000 rows on a live subscription, each row newer', live)
  else console.log(`a SNAP of 10,000 rows on a live subscription: not taken (${String(s.faults[0]).slice(0, 80)})`)
}

console.log(`(${sink} entries seen)`)
