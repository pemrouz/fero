// The version's text is the same byte for byte after E-62's cut round (client/DESIGN.md 5.5): the live
// functions are held to a frozen copy of them as they were at `1ab66c7c`, over a spread of epochs and
// sequences, the text made, the text read back, and the refusals of a text that is not one version's.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readVersionText, versionText, type Parts } from '../src/codec/version.ts'
import { frozenReadVersionText, frozenVersionText } from './version-frozen.ts'
import { lcg } from './bytes.ts'

const SEQ_TOP = 2 ** 47 - 1

/** A refusal's name, or null: what a call gave, for a comparison. */
const gave = <T>(f: () => T): { ok: T } | { why: string } => {
  try {
    return { ok: f() }
  } catch (e) {
    return { why: String((e as { why?: string }).why ?? e) }
  }
}

const epochs = (): number[] => {
  const out = Array.from({ length: 64 }, (_, i) => i)
  const next = lcg(0x6e62)
  for (let i = 0; i < 400; i++) out.push(64 + (next() % (65536 - 64)))
  out.push(255, 256, 1000, 4095, 4096, 65534, 65535)
  return out
}

const seqs = (): number[] => {
  const out = [0, 1, 2, 31, 32, 33, SEQ_TOP, SEQ_TOP - 1]
  // The edges of each digit count of the low nine and of the number as a whole, and one either side.
  for (let bits = 1; bits <= 47; bits++) for (const d of [-1, 0, 1]) out.push(Math.min(SEQ_TOP, Math.max(0, 2 ** bits + d)))
  for (const e of [20, 25, 45]) for (const d of [-1, 0, 1]) out.push(2 ** e + d)
  const next = lcg(0x4762)
  for (let i = 0; i < 600; i++) {
    const width = 1 + (next() % 47)
    out.push(Math.floor((next() / 2 ** 32) * 2 ** width) % (SEQ_TOP + 1))
  }
  return out
}

test('a version\'s text made is the frozen text byte for byte, over every spread epoch and many sequences', () => {
  const ss = seqs()
  let n = 0
  for (const e of epochs()) {
    for (const s of ss) {
      assert.equal(versionText(e, s), frozenVersionText(e, s), `epoch ${e}, sequence ${s}`)
      n++
    }
  }
  assert.ok(n > 100_000, `${n} versions compared`)
})

test('a version\'s text read back is the frozen read, parts and refusals alike', () => {
  const out: Parts = { epoch: 0, seq: 0 }
  const was: Parts = { epoch: 0, seq: 0 }
  const ss = seqs()
  for (const e of epochs()) {
    for (const s of ss) {
      const t = frozenVersionText(e, s)
      readVersionText(t, out)
      frozenReadVersionText(t, was)
      assert.deepEqual(out, was, t)
      assert.deepEqual(out, { epoch: e, seq: s }, t)
    }
  }
  // Texts that are not one version's, and numbers past 2^63: each is refused by the same name.
  const alphabet = '0123456789ABCDEFGHJKMNPQRSTVWXYZ'
  const bad: string[] = ['', '0', '1', '10', '2', '21', 'Z', 'ZZ', '3000', '1U', '1I', '1L', '1O', '1a', '1\u00e9', 'D0000000000000', 'E0000000000000', 'DZZZZZZZZZZZZ', 'DZZZZZZZZZZZZZ']
  const next = lcg(0x5eed)
  for (let i = 0; i < 4000; i++) {
    const len = 1 + (next() % 16)
    let t = ''
    for (let j = 0; j < len; j++) t += alphabet[next() % 32]
    // Half the draws carry the length digit that fits their length, so the read goes past its first check.
    bad.push(i & 1 ? alphabet[(len - 1) % 32] + t.slice(1) : t)
  }
  for (const t of bad) assert.deepEqual(gave(() => readVersionText(t, { epoch: 0, seq: 0 })), gave(() => frozenReadVersionText(t, { epoch: 0, seq: 0 })), JSON.stringify(t))
})

test('C6, the order pin: inside one partition the texts compare under < as their (epoch, sequence) do, and a plain sort gives the log order (spec/SURFACE.md 5.5 pick 8)', () => {
  // The versions of one partition's log, in its order: each text length's edges (1 to 13 digits:
  // 32^k - 1 and 32^k as epoch × 2^47 + sequence), a raised epoch whose sequence starts again
  // lower, epochs 63 and 64 (where a version passes what a JavaScript number holds exactly) and
  // the largest version.
  const at = new Map<string, Parts>()
  const put = (epoch: number, seq: number): void => { at.set(`${epoch}:${seq}`, { epoch, seq }) }
  for (let k = 1; k <= 13; k++) {
    for (const n of [2n ** BigInt(5 * k) - 1n, 2n ** BigInt(5 * k), 2n ** BigInt(5 * k) + 1n]) {
      if (n >= 2n ** 63n) continue
      put(Number(n >> 47n), Number(n & BigInt(SEQ_TOP)))
    }
  }
  put(0, 0)
  put(0, 7_000)
  put(1, 3)
  put(1, 1)
  put(2, 1)
  for (const s of [0, 1, 2, SEQ_TOP - 1, SEQ_TOP]) {
    put(63, s)
    put(64, s)
  }
  put(65_535, SEQ_TOP - 1)
  put(65_535, SEQ_TOP)
  const log = [...at.values()].sort((x, y) => (x.epoch - y.epoch) || (x.seq - y.seq))
  const texts = log.map((p) => versionText(p.epoch, p.seq))
  const lengths = new Set(texts.map((t) => t.length - 1))
  assert.deepEqual([...lengths].sort((x, y) => x - y), [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13], 'every length from 1 to 13 digits')
  for (let i = 0; i < log.length; i++) {
    for (let j = 0; j < log.length; j++) {
      const a = log[i] as Parts
      const b = log[j] as Parts
      const before = a.epoch < b.epoch || (a.epoch === b.epoch && a.seq < b.seq)
      assert.equal((texts[i] as string) < (texts[j] as string), before, `${texts[i]} < ${texts[j]}`)
    }
  }
  const next = lcg(0xa5)
  const shuffled = [...texts]
  for (let i = shuffled.length - 1; i > 0; i--) {
    const j = next() % (i + 1)
    const t = shuffled[i] as string
    shuffled[i] = shuffled[j] as string
    shuffled[j] = t
  }
  assert.notDeepEqual(shuffled, texts)
  assert.deepEqual(shuffled.sort(), texts, 'a plain sort of the texts is the log order')
})
