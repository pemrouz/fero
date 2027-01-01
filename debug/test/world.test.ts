// The log read from folders (debug/DESIGN.md 5, bar 1) on the test world's seeds, where leaders
// fall, tails are replaced and lives follow each other: each server's journal is put in a folder as
// a server's, and the lines read from them are the early tool's (world/debug.ts), which replays. And
// a journal that ends anywhere, as a live one does at any moment, never shows a line that is not
// among them: a line once shown stands. With the tapes beside them, each line's story names every
// copy of its ask that came to any server, as the early tool finds them.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { crc32 } from '../../client/src/codec/crc.ts'
import { Reader, Writer, hexOf } from '../../client/src/codec/num.ts'
import { putText } from '../../client/src/codec/text.ts'
import { Sim, THREADS, type Threads, loadModule, modulePath } from '../../world/wasm.ts'
import { fromTrace, logOf } from '../../world/debug.ts'
import { follow } from '../../world/follow.ts'
import { readArgs } from '../../world/options.ts'
import { Runner } from '../../world/runner.ts'
import { type SeedTrace, type ServerTrace, segments } from '../../world/tape.ts'
import { draws } from '../../client/test/script.ts'
import { Folder } from '../disk.ts'
import { STOOD, eventsIn } from '../events.ts'
import { Log } from '../log.ts'
import { Servers } from '../source.ts'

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

/**
 * Puts a server's tapes in `root`, each life in a folder of its own and each tape in three files, as
 * a long one is: the later two begin with the last tick and the links that were up. `ago` is how
 * long before the third the first two are said to be, in ms.
 */
const putTapes = (root: string, t: ServerTrace, ago = 0): void => {
  for (const [life, tapes] of t.tapes.entries()) {
    const dir = path.join(root, 'runs', String(life + 1))
    fs.mkdirSync(dir, { recursive: true })
    for (const [k, tape] of tapes.entries()) {
      const b = Buffer.from(tape), ends: number[] = [], ticks: number[] = []
      for (const r = new Reader(b, 36); !r.done();) {
        const tick = r.u8() === 3, len = r.varint()
        if (tick) ticks.push(r.at + 8)
        r.take(len)
        ends.push(r.at)
      }
      const cuts = [0, ends.length >> 2, Math.floor(ends.length / 3), ends.length]
      const at = (n: number): number => (n === 0 ? 36 : ends[n - 1] as number)
      const links = new Map<number, Uint8Array>()
      let tick: Uint8Array = new Uint8Array()
      for (const [i, n] of cuts.slice(0, 3).entries()) {
        for (const w of ticks) if (at(n) <= w && w < at(cuts[i + 1]!)) b.writeBigUInt64LE(b.readBigUInt64LE(w) - BigInt((2 - i) * ago), w)
        const mine = b.subarray(at(n), at(cuts[i + 1]!)), w = new Writer(), held = Buffer.concat([tick, ...links.values()])
        // How often the main thread had crossed the line, which no world's does.
        if (i > 0) { w.u8(STOOD); w.varint(1 + held.length); w.varint(0) }
        fs.writeFileSync(path.join(dir, `tape-${k}-${n}`), Buffer.concat([b.subarray(0, 36), w.bytes(), i > 0 ? held : new Uint8Array(), mine]))
        for (const { kind, body, at, end } of eventsIn(mine)) {
          if (kind === 3) tick = mine.subarray(at, end)
          else if (kind === 9) links.set(new Reader(body).u32(), mine.subarray(at, end))
          else if (kind === 10) links.delete(new Reader(body).u32())
        }
      }
    }
  }
}

/** Puts a server's journal in `root` as a server leaves it: each life a server start of its own, each group's `start` naming all of them. Gives how many entries took another's place. */
const putRoot = (root: string, t: ServerTrace, names: ReadonlyMap<string, string>, id = new Uint8Array(16)): number => {
  const segs = segments(t.journal).filter((s) => s.bytes.length >= 45)
  const word = (life: bigint): string => life.toString(16).padStart(16, '0')
  fs.mkdirSync(path.join(root, 'data', '#log'), { recursive: true })
  fs.writeFileSync(path.join(root, 'data', '#id'), id)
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
    putText(w, names.get(g.id) ?? g.id); w.raw(new Uint8Array(16)); w.u8(2); w.raw(Buffer.from(g.id, 'hex'))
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
    const { tr } = fromTrace('x', new Sim(module), trace)
    const early = logOf(tr)
    const names = new Map(early.entries.map((e) => [e.resource, e.name]))
    const roots = trace.map((t, i) => {
      const root = fs.mkdtempSync(path.join(scratch, `m${i}-`))
      // The world's disk ids (crates/sim/src/full_machines.rs).
      replaced += putRoot(root, t, names, new Uint8Array(16).fill(i + 1))
      putTapes(root, t)
      return root
    })
    const linesOf = (at: readonly string[]): string[] => {
      const log = new Log(at.map((r) => new Folder(r)))
      log.more()
      return log.lines().map((l) => `${l.table}/${l.group}:${l.index}.${l.k} ${l.record.seq}`)
    }
    const mine = linesOf(roots)
    const want = early.entries.slice(0, early.logged).filter((e) => e.what !== 'skipped').map((e) => `${e.name}/${e.group}:${e.index}.${e.k} ${e.seq}`)
    assert.ok(want.length > 50)
    assert.equal(new Set(mine).size, mine.length, 'each line once')
    const have = new Set(mine)
    assert.deepEqual(want.filter((l) => !have.has(l)), [], 'every line a copy applied')
    const servers = new Servers(roots)
    servers.more()
    const ids = new Map(early.entries.slice(0, early.logged).map((e) => [`${e.name}/${e.group}:${e.index}.${e.k}`, e.id]))
    const met = { asked: 0, 'passed on': 0, told: 0, copied: 0 }
    for (const l of servers.lines()) {
      const id = ids.get(`${l.table}/${l.group}:${l.index}.${l.k}`)
      if (id === undefined || id === null) continue
      const story = servers.story(l)
      const came = (tr.arrivals.get(id) ?? []).map((a) => `${a.via === 'member' ? 'passed on' : 'asked'} ${roots[a.s]} ${a.copy}`).sort()
      const copies = story.filter((h) => h.what === 'asked' || h.what === 'passed on')
      assert.deepEqual(copies.map((h) => `${h.what} ${h.server} ${h.copy}`).sort(), came, `who asked for ${id}`)
      // A world's first servers have their peer ids by number, not by their disk ids, so where no
      // frame of its own term is left its vote does not show who led: the one copy that came in no
      // frame does.
      const unsent = story.filter((h) => h.what === 'copied' && h.time === null).map((h) => (h as { server: string }).server)
      const led = story.find((h) => h.what === 'logged')!.server ?? unsent.shift()
      const sealed = follow(tr, early.writes.get(id)!).appended
      if (sealed !== null) assert.equal(led, roots[sealed.s], `${id}: who led`)
      assert.deepEqual(unsent, [], `${id}: when each other copy came`)
      for (const h of story) if (h.what in met) met[h.what as keyof typeof met]++
    }
    assert.ok(met.asked > 50 && met['passed on'] > 5 && met.told > 5, JSON.stringify(met))
    servers.close()
    // A long recording is not read from its start, and a link that came up long ago is still known.
    for (const [i, t] of trace.entries()) putTapes(roots[i]!, t, 600_000)
    const long = new Servers(roots)
    long.more()
    let late = 0
    for (const l of long.lines()) {
      const id = ids.get(`${l.table}/${l.group}:${l.index}.${l.k}`)
      const came = (tr.arrivals.get(id ?? '') ?? []).map((a) => `${a.via === 'member' ? 'passed on' : 'asked'} ${roots[a.s]} ${a.copy}`)
      for (const h of long.story(l)) if (h.what === 'asked' || h.what === 'passed on') {
        assert.ok(came.includes(`${h.what} ${h.server} ${h.copy}`), `who asked for ${id}, long after`)
        late++
      }
    }
    assert.ok(late > 10 && late < met.asked + met['passed on'], `${late} of ${met.asked + met['passed on']}`)
    long.close()
    // A copy may stop between the commit and the apply, so a folder can hold a last line no copy applied.
    const all = new Set(want)
    const draw = draws(n)
    let some = 0
    for (const t of trace) for (let i = 0; i < 6; i++) {
      const root = fs.mkdtempSync(path.join(scratch, 'part-'))
      putRoot(root, { ...t, journal: t.journal.subarray(0, 45 + draw(t.journal.length - 45)) }, names)
      const part = linesOf([root])
      some += part.length
      assert.deepEqual(part.filter((l) => !have.has(l)), [], 'a journal that ends early shows no other line')
    }
    assert.ok(some > 100)
    assert.ok(mine.filter((l) => !all.has(l)).length <= 3, `lines no copy applied: ${mine.filter((l) => !all.has(l)).join(', ')}`)
  })
}

test('the seeds replace tails', () => { assert.ok(replaced > 0) })
