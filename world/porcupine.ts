// Porcupine at a seed's end (client DESIGN 5.2; 2.18, C9a's pick 5): the seed's writes, each row
// a register with versions, checked by the Go program in `world/porcupine/`, built once into
// `target/porcupine/`. Reads and calls are left out: slice 1 has no fresh read, and F-04, M-mono
// and F-02's call half hold them. A write refused at issue made no attempt and is left out too.
import { spawnSync } from 'node:child_process'
import path from 'node:path'
import { readVersionText } from '../client/src/codec/version.ts'
import { type WriteOp } from './history.ts'
import { type Fold } from './log.ts'
import { ROOT } from './wasm.ts'

/** A version as one whole number: its epoch above its 47-bit sequence, as decimal text. */
const versionNumber = (text: string): string => {
  const v = readVersionText(text)
  return ((BigInt(v.epoch) << 47n) + BigInt(v.seq)).toString()
}

/**
 * The rows that writers the history does not hold wrote too (a server's own writes, a deriver's,
 * the scripted frames'), read from each group's committed log: a change, or a remove of nothing's
 * record, under a stream no write of the history has. Each as `<resource>/<row>`.
 */
export const otherRows = (folds: ReadonlyMap<string, Fold>, writes: readonly WriteOp[]): Set<string> => {
  const streams = new Set<bigint>()
  for (const w of writes) if (w.stream !== null) streams.add(w.stream)
  const out = new Set<string>()
  for (const [resource, fold] of folds) {
    for (const recs of fold.bySlot.values()) {
      for (const r of recs) {
        const nothing = r.record.body.kind === 'outcome' && r.record.body.outcome.kind === 'nothing'
        if ((r.kind === 'change' || nothing) && r.row !== null && (r.stream === null || !streams.has(r.stream))) out.add(`${resource}/${r.row}`)
      }
    }
  }
  return out
}

/** The checker's input: one JSON object a line, a write each (main.go's header). */
export const porcupineInput = (writes: readonly WriteOp[], other: ReadonlySet<string>): string => {
  const out: string[] = []
  for (const w of writes) {
    if (w.stream === null) continue
    const a = w.answer
    const outcome = a === null || (!a.done && a.outcome === 'unknown') ? 'unknown' : a.done ? 'ok' : a.code === 'conflict' ? 'conflict' : 'refused'
    const f = w.value === undefined ? 'remove' : w.guard === null ? 'write' : 'cas'
    const g = w.guard === null ? 'null' : versionNumber(w.guard)
    const v = a !== null && a.done ? versionNumber(a.text) : 'null'
    const k = `${w.resource}/${w.row}`
    out.push(`{"c":${w.process},"k":${JSON.stringify(k)},"f":"${f}","g":${g},"call":${w.invoked},"ret":${outcome === 'unknown' ? -1 : w.answered ?? -1},"out":"${outcome}","v":${v},"o":${other.has(k)}}`)
  }
  return out.join('\n') + '\n'
}

let built: string | null = null

/** The checker, built once a process; a box without Go fails here, by name. */
export const porcupineBin = (): string => {
  if (built !== null) return built
  const out = path.join(process.env['CARGO_TARGET_DIR'] ?? path.join(ROOT, 'target'), 'porcupine', 'porcupine')
  const r = spawnSync('go', ['build', '-o', out, '.'], { cwd: path.join(ROOT, 'world', 'porcupine'), encoding: 'utf8' })
  if (r.error !== undefined || r.status !== 0) throw new Error(`world: Porcupine's build failed (go build in world/porcupine): ${r.error?.message ?? r.stderr.trim()}`)
  built = out
  return out
}

/** Checks one seed's writes: null when they are linearizable, else the checker's line. */
export const porcupine = (writes: readonly WriteOp[], other: ReadonlySet<string>): string | null => {
  const r = spawnSync(porcupineBin(), [], { input: porcupineInput(writes, other), encoding: 'utf8' })
  const line = r.stdout.trim()
  if (r.status === 0 && line.startsWith('ok porcupine')) return null
  return line === '' ? `porcupine exited ${r.status}: ${r.stderr.trim()}` : line
}
