// E-62's timed pin (client DESIGN 5.5; spec/slices.json): a version's text, in TypeScript,
// for a slot at epoch 0 and at a raised epoch, against a bar of 50 ns. The reading closes
// SHAPES question 7: the version's split stands unless it misses. The pin's words, "a
// version's text read", fit both ways a client meets a text, so both are timed: made from a
// version, as an answer gives it to the app, and read back, as a guard the app hands in.
//
//   node --experimental-strip-types client/bench/version-text.ts
//
// Each case works on 4,096 versions of one slot spread over its epoch, in rounds of
// 1,000,000, after a warm-up; a line gives the middle round of nine. The last case takes two
// slots at raised epochs in turn, as a client with two groups meets them, so a text's cost is
// timed when the digits above the low nine change from one text to the next. A reading from a box
// that is not quiet is provisional (V5-41, V5-47): the bar is judged on the owner's machine.
import { readVersionText, versionText, type Parts } from '../src/codec/version.ts'

const BAR_NS = 50
const ROUNDS = 9
const N = 1_000_000

const seqs = (): number[] => {
  const out: number[] = []
  let x = 1
  for (let i = 0; i < 4096; i++) {
    x = (x * 48271 + 11) % 2 ** 31
    out.push(i % 3 === 0 ? i : x * (1 + (i % 7))) // from 1 digit to 7, as a slot's sequences run
  }
  return out
}

let sink = 0
const timed = (f: () => void): number => {
  const t0 = performance.now()
  f()
  return ((performance.now() - t0) * 1e6) / N
}

const made = (epochs: readonly number[], list: number[]) => () => {
  const e = epochs.length
  for (let i = 0; i < N; i++) sink += versionText(epochs[i % e] as number, list[i & 4095] as number).length
}
const read = (texts: string[]) => () => {
  const out: Parts = { epoch: 0, seq: 0 }
  for (let i = 0; i < N; i++) sink += readVersionText(texts[i & 4095] as string, out).seq
}

const middle = (f: () => void): [number, number, number] => {
  for (let i = 0; i < 3; i++) timed(f)
  const runs = Array.from({ length: ROUNDS }, () => timed(f)).sort((a, b) => a - b)
  return [runs[ROUNDS >> 1] as number, runs[0] as number, runs[ROUNDS - 1] as number]
}

let worst = 0
const list = seqs()
const CASES: ReadonlyArray<readonly [string, readonly number[]]> = [
  ['epoch 0', [0]], ['raised epoch 1,000', [1000]], ['raised epoch 65,535', [65535]],
  ['raised epochs 1,000 and 65,535 in turn', [1000, 65535]],
]
for (const [name, epochs] of CASES) {
  const texts = list.map((s, i) => versionText(epochs[i % epochs.length] as number, s))
  for (const [how, f] of [['made', made(epochs, list)], ['read', read(texts)]] as const) {
    const [mid, lo, hi] = middle(f)
    worst = Math.max(worst, mid)
    console.log(`version text ${how}, ${name}: ${mid.toFixed(1)} ns (runs ${lo.toFixed(1)} to ${hi.toFixed(1)}), bar ${BAR_NS} ns`)
  }
}
if (sink === -1) console.log('')
console.log(`${worst <= BAR_NS ? 'ok' : 'FAIL'} version-text: worst ${worst.toFixed(1)} ns against ${BAR_NS} ns (provisional unless on the quiet machine)`)
