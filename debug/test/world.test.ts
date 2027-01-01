// The log read from folders (debug/DESIGN.md 5, bar 1) on the test world's seeds, where leaders
// fall, tails are replaced and lives follow each other: each server's journal is put in a folder as
// a server's, and the lines read from them are the early tool's (world/debug.ts), which replays. And
// a journal that ends anywhere, as a live one does at any moment, never shows a line that is not
// among them: a line once shown stands.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { crc32 } from '../../client/src/codec/crc.ts'
import { Writer, hexOf } from '../../client/src/codec/num.ts'
import { putText } from '../../client/src/codec/text.ts'
import { Sim, THREADS, type Threads, loadModule, modulePath } from '../../world/wasm.ts'
import { fromTrace, logOf } from '../../world/debug.ts'
import { readArgs } from '../../world/options.ts'
import { Runner } from '../../world/runner.ts'
import { type SeedTrace, type ServerTrace, segments } from '../../world/tape.ts'
import { draws } from '../../client/test/script.ts'
import { Folder } from '../disk.ts'
import { Log } from '../log.ts'

const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-debug-world-'))
after(() => { fs.rmSync(scratch, { recursive: true, force: true }) })
const module = loadModule(modulePath())

const ROW_HEAD = 40
/** Each group a journal's rows name, by its id in hex and its number, and how many of its entries took another's place. */
const groupsOf = (segs: readonly { bytes: Uint8Array }[]): Map<string, { id: string, group: number, last: number, replaced: number }> => {
  const out = new Map<string, { id: string, group: number, last: number, replaced: number }>()
  for (const { bytes } of segs) {
    const b = Buffer.from(bytes.buffer, bytes.byteOffset, bytes.length)
    for (let at = 45; at + ROW_HEAD <= b.length; at += ROW_HEAD + b.readUInt32LE(at + 4)) {
      const g = { id: hexOf(b.subarray(at + 16, at + 32)), group: b.readUInt16LE(at + 32), last: 0, replaced: 0 }
      const was = out.get(`${g.id}/${g.group}`) ?? out.set(`${g.id}/${g.group}`, g).get(`${g.id}/${g.group}`)!
      if (b[at] !== 1 || at + ROW_HEAD + 8 > b.length) continue
      const index = Number(b.readBigUInt64LE(at + ROW_HEAD))
      if (index <= was.last) was.replaced++
      was.last = index
    }
  }
  return out
}

/** Puts a server's journal in `root` as a server leaves it: each life a server start of its own, each group's `start` naming all of them. Gives how many entries took another's place. */
const putRoot = (root: string, t: ServerTrace): number => {
  const segs = segments(t.journal).filter((s) => s.bytes.length >= 45)
  const word = (life: bigint): string => life.toString(16).padStart(16, '0')
  fs.mkdirSync(path.join(root, 'data', '#log'), { recursive: true })
  for (const s of segs) fs.writeFileSync(path.join(root, 'data', '#log', `${word(s.life)}-${s.first}`), s.bytes)
  let replaced = 0
  for (const g of groupsOf(segs).values()) {
    replaced += g.replaced
    const dir = path.join(root, 'data', g.id, String(g.group))
    fs.mkdirSync(dir, { recursive: true })
    const last = segs.at(-1)!
    fs.writeFileSync(path.join(dir, 'hold-1'), `fero-hold 1 word=${word(last.life)} made=1\n`)
    const w = new Writer()
    const sealed = (from: number): void => w.u32(crc32(w.bytes().slice(from)))
    w.u32(0x524546f5); w.u8(10); w.u16(1); w.u8(0); w.u64(last.life); w.raw(new Uint8Array(16))
    sealed(0)
    putText(w, g.id); w.raw(new Uint8Array(16)); w.u8(2); w.raw(Buffer.from(g.id, 'hex'))
    for (const v of [1n, last.life, 0n, 0n, 0n]) w.u64(v)
    w.u8(0); w.u32(segs.length - 1)
    for (const [i, s] of segs.slice(0, -1).entries()) for (const v of [s.life, s.first, segs[i + 1]!.first - 1n]) w.u64(v)
    w.u64(last.first)
    sealed(36)
    fs.writeFileSync(path.join(dir, `start-1-${word(last.life)}`), w.bytes())
  }
  return replaced
}

const seed = async (config: 'base' | 'churn', n: number, threads: Threads): Promise<SeedTrace> => {
  const r = new Runner(module, readArgs(['--keep', fs.mkdtempSync(path.join(scratch, 'keep-')), '--threads', threads], {}))
  try {
    await r.load()
    await r.seed(config, n)
    return r.tapes.trace as SeedTrace
  } finally {
    r.close()
  }
}

let replaced = 0
for (const threads of THREADS) for (const [config, n] of [['base', 1], ['base', 2], ['base', 3], ['churn', 1]] as const) {
  test(`${config} seed ${n}, ${threads}: the folders' lines are the replay's`, async () => {
    const trace = await seed(config, n, threads)
    const roots = trace.map((t, i) => {
      const root = fs.mkdtempSync(path.join(scratch, `m${i}-`))
      replaced += putRoot(root, t)
      return root
    })
    const linesOf = (at: readonly string[]): string[] => {
      const log = new Log(at.map((r) => new Folder(r)))
      log.more()
      return log.lines().map((l) => `${l.table}/${l.group}:${l.index}.${l.k} ${l.record.seq}`)
    }
    const mine = linesOf(roots)
    const early = logOf(fromTrace('x', new Sim(module), trace).tr)
    const want = early.entries.slice(0, early.logged).filter((e) => e.what !== 'skipped').map((e) => `${e.resource}/${e.group}:${e.index}.${e.k} ${e.seq}`)
    assert.ok(want.length > 50)
    assert.equal(new Set(mine).size, mine.length, 'each line once')
    const have = new Set(mine)
    assert.deepEqual(want.filter((l) => !have.has(l)), [], 'every line a copy applied')
    // A copy may stop between the commit and the apply, so a folder can hold a last line no copy applied.
    const all = new Set(want)
    const draw = draws(n)
    let some = 0
    for (const t of trace) for (let i = 0; i < 6; i++) {
      const root = fs.mkdtempSync(path.join(scratch, 'part-'))
      putRoot(root, { ...t, journal: t.journal.subarray(0, 45 + draw(t.journal.length - 45)) })
      const part = linesOf([root])
      some += part.length
      assert.deepEqual(part.filter((l) => !have.has(l)), [], 'a journal that ends early shows no other line')
    }
    assert.ok(some > 100)
    assert.ok(mine.filter((l) => !all.has(l)).length <= 3, `lines no copy applied: ${mine.filter((l) => !all.has(l)).join(', ')}`)
  })
}

test('the seeds replace tails', () => { assert.ok(replaced > 0) })
