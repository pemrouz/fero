// The addon (spec/SHELL.md 2.8, "As built at H8"): one real server in this process, outside any
// world, its line the addon's (server/line.ts) and its main thread the live shell's
// (server/shell.ts). A server's open by `fero`, an own write, a read through `data`, health
// rows (call 4), a close made between turns, a stop and a start again on the same dir, and the
// take room an external buffer (7.1, risk 9). And, in a child process, the addon across a
// process's Node environments ("H8's review fixes", fix 1).
//
// The addon is the repo's release build, built here by cargo unless FERO_ADDON names one. Node
// gives a process one addon server, so the tests run in order, in this one file. Each test has a
// time limit and an `after` hook stops a shell left running, so a hang fails its test and the file
// still ends (H8's review, plants D and G); the server suite adds a limit on the whole file.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import net from 'node:net'
import { spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'
import { line, lineRoom, startLine, stopLine, type Settings } from '../line.ts'
import { startShell, stopShell } from '../shell.ts'
import { TAKE_ROOM, type Main } from '../main.ts'
import { fero, type ServerOpened } from '../open.ts'
import { Reader } from '../../client/src/codec/num.ts'

const repo = fileURLToPath(new URL('../../', import.meta.url))
if (process.env['FERO_ADDON'] === undefined) {
  const built = spawnSync('cargo', ['build', '-q', '--release', '-p', 'node'], { cwd: repo, stdio: 'inherit' })
  if (built.status !== 0) throw new Error('addon test: cargo build -p node failed')
}

/** A port free on loopback now. */
const port = (): Promise<number> => new Promise((ok, no) => {
  const s = net.createServer()
  s.once('error', no)
  s.listen(0, '127.0.0.1', () => {
    const a = s.address()
    s.close(() => { ok(typeof a === 'object' && a !== null ? a.port : 0) })
  })
})

const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-addon-'))
process.on('exit', () => { fs.rmSync(scratch, { recursive: true, force: true }) })

/** Waits until `f()` holds, or fails after `ms`. */
const until = async (what: string, f: () => boolean, ms = 20_000): Promise<void> => {
  const end = Date.now() + ms
  while (!f()) {
    if (Date.now() > end) throw new Error(`addon test: ${what}: not within ${ms} ms`)
    await new Promise((ok) => { setTimeout(ok, 5) })
  }
}

/** A group row of call 4 (SHAPES 10.5, slice 1's least). */
interface GroupRow { id: string, group: number, role: number, term: number, leader: number, commit: number, applied: number }

/** Call 4's rows: the journal's durable mark, each group's row, each member link up. */
const health = (): { durable: number | null, groups: GroupRow[], links: number[] } => {
  const buf = new Uint8Array(64 * 1024)
  const n = line().health(buf)
  const r = new Reader(buf.subarray(0, n))
  const out: { durable: number | null, groups: GroupRow[], links: number[] } = { durable: null, groups: [], links: [] }
  while (!r.done()) {
    const kind = r.u8()
    const body = new Reader(r.take(r.varint()))
    if (kind === 3) out.durable = body.varint()
    else if (kind === 1) {
      const id = [...body.take(16)].map((b) => b.toString(16).padStart(2, '0')).join('')
      out.groups.push({ id, group: body.u16(), role: body.u8(), term: body.varint(), leader: body.varint(), commit: body.varint(), applied: body.varint() })
    } else if (kind === 2) out.links.push(body.u32())
    else throw new Error(`addon test: a health row of kind ${kind}`)
    assert.ok(body.done(), `a health row of kind ${kind} read whole`)
  }
  return out
}

/** A handle's rows as `data` reads them, each time they change. */
const watch = (h: ServerOpened): unknown[] => {
  const sets: unknown[] = []
  const obj = {}
  Object.defineProperty(obj, 'v', { set: (x: unknown) => { sets.push(JSON.parse(JSON.stringify(x))) }, enumerable: true })
  h.data.connect(obj, 'v')
  return sets
}

let settings: Settings
let m: Main

/** Each test's time limit, in ms: a hang fails its test. */
const LIMIT = { timeout: 60_000 }

after(() => {
  // A test that failed or timed out may leave the shell running; stopped, so the file ends.
  try { stopShell() } catch { /* none runs */ }
})

/** Whether this Node's V8 runs its memory sandbox, which refuses an external buffer (7.1, risk 9). */
const sandbox = Number((process.config.variables as Record<string, unknown>)['v8_enable_sandbox'] ?? 0) !== 0

test('outside a world the addon starts one server; its take room is one external buffer (risk 9)', LIMIT, async () => {
  settings = { project: 'shop', hosts: [`127.0.0.1:${await port()}`], me: 0, dir: path.join(scratch, 'one') }
  fs.mkdirSync(settings.dir)
  m = startShell(settings)
  assert.throws(() => startShell(settings), /already started/)
  assert.throws(() => startLine(settings, () => {}), /already installed/)
  const room = lineRoom()
  if (sandbox) {
    // V8 refuses the external buffer: every take is copied (the worker row below runs a whole
    // shell so).
    assert.ok(room === null, 'a Node with V8\'s sandbox on gives no take room')
  } else {
    // On this box's Node 22, V8's sandbox is off and the external buffer is made: takes are in place.
    assert.ok(room !== null, 'V8 refused the external buffer with its sandbox off')
    assert.equal(room.length, TAKE_ROOM)
    assert.ok(room.buffer instanceof ArrayBuffer)
    assert.equal(room.buffer.byteLength, TAKE_ROOM)
    // A view over part of the take room is refused, through the addon (H8's review, plant A).
    assert.throws(() => line().take(room.subarray(1)), /a buffer over part of the take room/)
    assert.throws(() => line().take(room.subarray(0, 64)), /a buffer over part of the take room/)
  }
  // `#sessions`, opened at the start: both its groups led by this one host, in term 1 or later.
  await until('#sessions led', () => { const g = health().groups; return g.length === 2 && g.every((x) => x.role === 1 && x.leader === 1) })
  const h = health()
  assert.ok(h.durable !== null, 'the journal row comes first')
  assert.deepEqual(h.links, [], 'one host: no member link')
  // A buffer over a SharedArrayBuffer, which another thread may write during the call, is refused
  // (H8's review, fix 3).
  assert.throws(() => line().health(new Uint8Array(new SharedArrayBuffer(64))), /a Uint8Array over a SharedArrayBuffer/)
})

test('a server\'s open by fero outside a world, an own write and a read through data, all over the addon', LIMIT, async () => {
  const orders = await fero('orders', { server: true }) as ServerOpened
  assert.equal(orders.name, 'orders')
  await until('orders led', () => health().groups.filter((g) => g.role === 1).length === 4)
  const sets = watch(orders)
  await orders.set(['k1'], { qty: 2 })
  await orders.set(['k2'], { qty: 5 })
  await until('the rows in data', () => JSON.stringify(sets.at(-1)) === JSON.stringify({ k1: { qty: 2 }, k2: { qty: 5 } }))
  assert.ok(m.counts.handIns >= 2 && m.counts.asks >= 2, 'own asks went down by call 1')
  // A refusal of the founding: one host, so listen: false is that host, and copies: 3 is not.
  await assert.rejects(fero('totals', { server: true, copies: 3 }), /copies asks for 3 voters, and this cluster has 1 host/)
  await orders.destroy()
})

test('a close made between turns reaches the line: the next take and a health read show it gone', LIMIT, async () => {
  const totals = await fero('totals', { server: true }) as ServerOpened
  await until('totals led', () => health().groups.filter((g) => g.role === 1).length === 4)
  const before = health().groups.map((g) => g.id)
  // From a timer, not from a wake's turn: the last handle's destroy closes the resource (call 8).
  await new Promise<void>((ok, no) => { setTimeout(() => { totals.destroy().then(() => { ok() }, no) }, 1) })
  const after = health().groups
  assert.equal(after.length, 2, 'only #sessions\' groups are left')
  assert.ok(after.every((g) => before.includes(g.id)))
  // The next take holds nothing of it, and an open again gets a new copy, led and applied.
  const again = await fero('totals', { server: true }) as ServerOpened
  await until('totals led again', () => health().groups.filter((g) => g.role === 1).length === 4)
  await again.set(['t'], 1)
  await again.destroy()
})

test('a stop, and a start again on the same dir: the rows come back from the journal, in the same take room', LIMIT, async () => {
  const first = lineRoom()
  stopShell()
  assert.throws(() => line(), /no line is installed/)
  assert.throws(() => stopShell(), /no server runs/)
  assert.throws(() => stopLine(), /no live server runs/)
  assert.equal(lineRoom(), null)
  m = startShell(settings)
  // The take room is one for the process, and its view is kept across starts (fix 2; fix 1).
  // Held by `===`, not assert.equal: that one's failure would print a diff of 1 MiB of bytes.
  assert.ok(lineRoom() === first, 'the same view of the same take room')
  const orders = await fero('orders', { server: true }) as ServerOpened
  const sets = watch(orders)
  await until('the rows read again', () => JSON.stringify(sets.at(-1)) === JSON.stringify({ k1: { qty: 2 }, k2: { qty: 5 } }))
  stopShell()
})

test('a start the addon refuses throws its SHAPES 11.7 name, and leaves no line', LIMIT, async () => {
  const bad = { ...settings, me: 3 }
  assert.throws(() => startShell(bad), (e: unknown) => e instanceof Error && (e as { code?: string }).code === 'config' && /me 3, not a place among 1 hosts/.test(e.message))
  assert.throws(() => line(), /no line is installed/)
  assert.equal(lineRoom(), null)
})

test('a start that fails on the system throws config with the system\'s words, and leaves no line (V5-61)', LIMIT, async () => {
  const gone = { ...settings, dir: path.join(scratch, 'no', 'such', 'dir') }
  assert.throws(() => startShell(gone), (e: unknown) => e instanceof Error && (e as { code?: string }).code === 'config' && /config \(120\): the server did not start: /.test(e.message) && /No such file or directory/.test(e.message), 'a dir that does not exist')
  assert.throws(() => line(), /no line is installed/)
  assert.equal(lineRoom(), null)
})

test('a worker that starts the server and ends: the main thread\'s calls are refused, then its own server runs on the same dir, every take copied (H8\'s review, fix 1)', LIMIT, async () => {
  // In a child process (crates/node/tests/envs.mjs), so a crash fails this row and not the suite.
  const dir = path.join(scratch, 'envs')
  fs.mkdirSync(dir)
  const file = process.env['FERO_ADDON'] ?? path.join(repo, 'target', 'release', 'libfero_node.so')
  const child = path.join(repo, 'crates', 'node', 'tests', 'envs.mjs')
  const r = spawnSync(process.execPath, ['--experimental-strip-types', '--no-warnings', child, dir, `127.0.0.1:${await port()}`, file], {
    encoding: 'utf8', timeout: 50_000, env: { ...process.env, FERO_ADDON: file },
  })
  assert.equal(r.signal, null, `the child was stopped by ${String(r.signal)} (a crash, or a wake not let go):\n${r.stdout}${r.stderr}`)
  assert.equal(r.status, 0, `${r.stdout}${r.stderr}`)
  assert.match(r.stdout, /^ok$/m)
})

