// The real half of the sketch: three real servers and a client make method calls, then each
// recorded call is replayed against the old `place` and the new one.
//
//   node sketches/ai-change/real/run.ts [--kill] [<root>]
//
// With --kill the client calls for about 8 s, and 2 s in, server 1 is killed with SIGKILL and
// started again on its dir, so its tapes hold two lives and some calls meet a lost leader.
//
// 1. Starts the three servers (server.ts) and the client (client.ts) with fero.spawn, waits for the
//    client's `settled`, then stops the servers with Ctrl-C.
// 2. Runs `io`'s example `trace` on the three dirs (built by cargo if not there): each life's tape
//    and its line view, replayed native.
// 3. Replays every call of every life with the old handlers, then the new.
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { spawnSync } from 'node:child_process'
import { fero, type Spawned } from '../../../server/index.ts'
import { type Feed, type Tables, replayReal } from '../compare.ts'
import { readCall } from '../words.ts'
import { oldMethods, newMethods } from './app.ts'

const ROOT = path.resolve(import.meta.dirname, '../../..')
const kill = process.argv.includes('--kill')
const root = process.argv.slice(2).find((a) => a !== '--kill') ?? fs.mkdtempSync(path.join(os.tmpdir(), 'ai-change-real-'))
const sleep = (ms: number): Promise<void> => new Promise((ok) => { setTimeout(ok, ms) })
const until = async (what: string, s: number, f: () => boolean): Promise<void> => {
  const end = Date.now() + s * 1000
  while (!f()) {
    if (Date.now() > end) throw new Error(`${what}: not within ${s} s`)
    await sleep(50)
  }
}

// 1. The run.
const file = (name: string): string => path.join(import.meta.dirname, `${name}.ts`)
const servers: Spawned[] = [1, 2, 3].map((n) => fero.spawn(file('server'), [String(n), root]))
await until('three servers up', 30, () => servers.every((s) => s.out.includes(' up, pid ')))
if (kill) Object.assign(process.env, { SKETCH_CALLS: '80', SKETCH_PACE_MS: '100' })
const client = fero.spawn(file('client'), [])
if (kill) {
  await sleep(2000)
  ;(servers[0] as Spawned).child.kill('SIGKILL')
  await (servers[0] as Spawned).exited
  console.log('run: server 1 killed; started again')
  servers[0] = fero.spawn(file('server'), ['1', root])
}
await until('the client settled', 90, () => client.out.includes('settled'))
if (kill) await until('server 1 up again', 30, () => (servers[0] as Spawned).out.includes(' up, pid '))
console.log(`run: ${client.out.split('\n').filter((l) => l.startsWith('calls') || l.startsWith('first')).join('; ')}`)
await client.exited
for (const s of servers) await s.stop()

// 2. The trace.
const bin = path.join(ROOT, 'target/release/examples/trace')
if (!fs.existsSync(bin)) spawnSync('cargo', ['build', '-q', '--release', '-p', 'io', '--example', 'trace'], { cwd: ROOT, stdio: 'inherit' })
const out = path.join(root, 'trace')
const t = spawnSync(bin, ['--out', out, ...[1, 2, 3].map((n) => path.join(root, String(n)))], { encoding: 'utf8' })
console.log(`trace: ${(t.stdout + t.stderr).trim().split('\n').at(-1)}`)

// 3. The replay. Its calls make no own ask, so its client maker and draws are never used.
const lives = (readRealLives(out))
const feedOf = (t: Readonly<Record<string, Handler>>): Feed => ({
  sim: null as unknown as Feed['sim'],
  makeClient: () => { throw new Error('the sketch\'s real calls make no own ask') },
  draws: (_f, make) => make(),
  tables: ((name: string) => (name === 'orders' ? t : null)) as Tables,
})
type Handler = (typeof oldMethods)[string]
for (const [label, t] of [['old', oldMethods], ['new', newMethods]] as const) {
  const r = await replayReal(feedOf(t), lives)
  const differ = r.diffs.filter((d) => d.differs !== null)
  console.log(`${label} code: ${r.calls - differ.length} of ${r.calls} calls the same${r.gaps.length > 0 ? `; ${r.gaps.length} lives not replayed: ${r.gaps.join('; ')}` : ''}`)
  for (const d of differ.slice(0, 3)) {
    const x = readCall('', d)
    console.log(`    ${d.method}(${JSON.stringify(d.arg)}) on ${[d.resource, ...d.path].join('.')}  [${x.where}]: ${x.moved}`)
    console.log(`        was: ${x.was.end}; writes [${x.was.writes.join(', ')}]`)
    console.log(`        now: ${x.now.end}; writes [${x.now.writes.join(', ')}]`)
  }
}

/** Each server's lives as `readReal` reads them (its Trace keeps them private). */
function readRealLives(folder: string): { l: number, tape: Uint8Array, views: () => string | { sent: Uint8Array, lines: Uint8Array } }[][] {
  const out: { l: number, tape: Uint8Array, views: () => string | { sent: Uint8Array, lines: Uint8Array } }[][] = []
  for (const name of fs.readdirSync(folder)) {
    const m = /^s(\d+)$/.exec(name)
    if (m === null) continue
    const dir = path.join(folder, name)
    const epochs = fs.readdirSync(dir).map((f) => /^(\d+)\.tape$/.exec(f)?.[1]).filter((x) => x !== undefined).map(Number).sort((a, b) => a - b)
    const f = (l: number, ext: string): Uint8Array => new Uint8Array(fs.readFileSync(path.join(dir, `${l}.${ext}`)))
    out[Number(m[1])] = epochs.map((l) => ({ l, tape: f(l, 'tape'), views: () => (fs.existsSync(path.join(dir, `${l}.gap`)) ? fs.readFileSync(path.join(dir, `${l}.gap`), 'utf8') : { sent: f(l, 'sent'), lines: f(l, 'lines') }) }))
  }
  return Array.from(out, (x) => x ?? [])
}
