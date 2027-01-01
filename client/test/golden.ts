// wire's golden files as the tests read them (client DESIGN 3.3): a file's meaning and bytes, and
// the parts of a meaning, JSON, as the codec's values. The client's golden test and the server's
// hand-in test both read by it, so a new form cannot read in one and throw in the other.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { type AskWrite, type Guard, type Op } from '../src/codec/ask.ts'
import { type Change, type Step } from '../src/codec/change.ts'

export const GOLDEN = new URL('../../crates/wire/golden/', import.meta.url)

/** A meaning, or a part of one, as its JSON reads. */
export type J = any

/** Lowercase hex as bytes. */
export const unhex = (s: string): Uint8Array => {
  assert.match(s, /^([0-9a-f]{2})*$/, `"${s}" is not lowercase hex`)
  const out = new Uint8Array(s.length / 2)
  for (let i = 0; i < out.length; i++) out[i] = parseInt(s.slice(2 * i, 2 * i + 2), 16)
  return out
}

/** A golden file's meaning and bytes, read as wire's golden test reads them. */
export const parse = (name: string, text: string): { meaning: J, bytes: Uint8Array } => {
  const lines = text.split('\n')
  if (lines[lines.length - 1] === '') lines.pop()
  const first = lines[0] ?? ''
  assert.ok(first.startsWith('= '), `${name}:1: the first line is not "= " and the meaning`)
  const out: number[] = []
  for (let n = 1; n < lines.length; n++) {
    const line = lines[n] as string
    const at = `${name}:${n + 1}`
    const hash = line.indexOf('#')
    assert.ok(hash >= 0, `${at}: no "#" and SHAPES field`)
    assert.ok(line.slice(hash + 1).trimStart().startsWith('SHAPES '), `${at}: the field does not name SHAPES`)
    const tokens = line.slice(0, hash).split(/\s+/).filter((t) => t !== '')
    assert.ok(tokens.length > 0, `${at}: no bytes`)
    for (const t of tokens) {
      assert.match(t, /^[0-9a-f]{2}$/, `${at}: "${t}" is not two lowercase hex digits`)
      out.push(parseInt(t, 16))
    }
  }
  return { meaning: JSON.parse(first.slice(2)), bytes: Uint8Array.from(out) }
}

/** A float's bits, as 16 hex digits, as the number they are. */
const floatOf = (bits: string): number => {
  const v = new DataView(new ArrayBuffer(8))
  v.setBigUint64(0, BigInt('0x' + bits))
  return v.getFloat64(0)
}

export const valueOf = (j: J): unknown => {
  switch (j[0]) {
    case 'null': return null
    case 'undefined': return undefined
    case 'bool': return j[1]
    case 'int': return Number(j[1])
    case 'float': return floatOf(j[1])
    case 'text': return j[1]
    case 'bytes': return unhex(j[1])
    case 'array': return (j[1] as J[]).map(valueOf)
    case 'object': {
      const o: Record<string, unknown> = {}
      for (const [k, v] of j[1] as [string, J][]) Object.defineProperty(o, k, { value: valueOf(v), writable: true, enumerable: true, configurable: true })
      return o
    }
    default: throw new Error(`a value of kind ${j[0]}`)
  }
}

export const stepOf = (j: J): Step => j[0] === 'text' ? j[1] : Number(j[1])

export const changeOf = (j: J): Change => ({
  type: j.type,
  rows: j.rows.map(stepOf),
  path: j.path.map(stepOf),
  at: j.at === null ? null : stepOf(j.at),
  value: j.type === 'remove' ? undefined : valueOf(j.value),
})

export const partsOf = (j: J) => ({ epoch: Number(j.epoch), seq: Number(j.seq) })

const guardOf = (j: J): Guard => {
  switch (j[0]) {
    case 'version': return { kind: 'version', version: partsOf(j[1]) }
    case 'equals': return { kind: 'equals', value: valueOf(j[1]) }
    case 'lock': return { kind: 'lock', name: j[1], token: partsOf(j[2]) }
    default: return { kind: j[0] }
  }
}

const boundOf = (j: J): { value: unknown } | null => (j === null ? null : { value: valueOf(j) })
const opOf = (j: J): Op => j[0] === 'bounded' ? { kind: 'bounded', min: boundOf(j[1].min), max: boundOf(j[1].max) } : { kind: j[0] }

/**
 * An ask's write, or a hand-in's, as wire's golden_link.rs prints one: its `op` (field 16), its
 * `ttl` (field 20), its `tie` (more-flags bit 1, spec/SURFACE.md 5.17) and a room write's `room`
 * (5.9) are there only when it has them.
 */
export const writeOf = (j: J): AskWrite => {
  const w: AskWrite = { change: changeOf(j.change), guard: guardOf(j.guard), marked: j.mark }
  if (j.ttl !== undefined) w.ttl = Number(j.ttl)
  if (j.tie === true) w.tie = true
  if (j.op !== undefined) w.op = opOf(j.op)
  if (j.room === true) w.room = true
  return w
}

/** A golden file's message: its whole bytes, and its body past the six bytes of its head. */
export const golden = (name: string): { bytes: Uint8Array, body: Uint8Array, meaning: Record<string, unknown> } => {
  const { meaning, bytes } = parse(name, readFileSync(new URL(`${name}.txt`, GOLDEN), 'utf8'))
  return { bytes, body: bytes.subarray(6), meaning }
}
