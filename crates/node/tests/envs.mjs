// The addon across a process's Node environments (spec/SHELL.md 2.8, "H8's review fixes", fix
// 1). server/test/addon.test.ts runs it in a child process of its own, so a crash fails that row
// and not the suite. It needs --experimental-strip-types and takes three arguments: a dir that
// exists, a free host, and the addon's file. It prints `ok` and ends by itself, with no
// process.exit: a wake that is not let go keeps it alive, and the row's time limit fails it.
//
// A worker starts the process's server and takes the take room's view. The main thread's calls
// on that server are refused, each a plain Error. The worker is ended: Node tears its
// environment down, and the addon's cleanup hook stops the server and lets the wake go before
// Node frees it. The main thread's calls then find no server, and no wake comes. The main thread
// starts a server of its own on the same dir; room() gives null, since the worker had the one
// view, so every take is copied (risk 9's fallback), and the main thread's own wakes reach its
// loop as it opens a resource and reads its rows through `data`. Along the way, an argument over a
// SharedArrayBuffer is refused (fix 3), and so is a kind that is not a whole number from 0 to 255
// (fix 5).
import { Worker } from 'node:worker_threads'
import assert from 'node:assert/strict'
import { lineRoom } from '../../../server/line.ts'
import { openInput, roomInput } from '../../../server/calls.ts'
import { startShell, stopShell } from '../../../server/shell.ts'
import { fero } from '../../../server/open.ts'
import { Writer } from '../../../client/src/codec/num.ts'
import { putValue } from '../../../client/src/codec/value.ts'

const [dir, host, file] = process.argv.slice(2)
const settings = { project: 'shop', hosts: [host], me: 0, dir }
const value = (v) => { const w = new Writer(); putValue(w, v); return w.copy() }
const sleep = (ms) => new Promise((ok) => { setTimeout(ok, ms) })
const say = (s) => { process.stdout.write(`${s}\n`) }

// 1. A worker starts the server and takes the room's view.
const w = new Worker(new URL('./envs-worker.mjs', import.meta.url), { workerData: settings })
const told = await new Promise((ok, no) => { w.once('message', ok); w.once('error', no) })
assert.deepEqual(told, { room: true }, 'the worker got the take room\'s view')
say('a worker started the server')

// 2. The main thread loads the addon too; each of its calls on the worker's server is refused.
const m = { exports: {} }
process.dlopen(m, file)
const a = m.exports
const another = (e) => e instanceof Error && e.code === undefined && /another of its Node environments/.test(e.message)
const open = () => a.step(14, openInput('#sessions', value({})), null)
assert.throws(open, another)
assert.throws(() => a.room(), another)
assert.throws(() => a.stop(), another)
assert.throws(() => a.start(value(settings), () => {}), /already started/)
say('the main thread\'s calls on it were refused')

// 3. The worker is ended; then memory Node freed is used again.
await w.terminate()
await sleep(200)
const junk = []
for (let i = 0; i < 2000; i++) junk.push(Buffer.alloc(256, 0x41))

// 4. No server runs: the main thread's calls find none, and no wake comes.
assert.throws(open, /a line call before start\(\)/)
assert.throws(() => a.stop(), /stop\(\) before start\(\)/)
// An argument over a SharedArrayBuffer, which another thread may write during the call, is
// refused before anything else is read (fix 3): the settings, an input, a buffer.
const shared = (b) => { const u = new Uint8Array(new SharedArrayBuffer(b.length)); u.set(b); return u }
const sab = /a Uint8Array over a SharedArrayBuffer/
assert.throws(() => a.start(shared(value(settings)), () => {}), sab)
assert.throws(() => a.step(14, shared(openInput('#sessions', value({}))), null), sab)
assert.throws(() => a.step(16, roomInput(8), new Uint8Array(new SharedArrayBuffer(8))), sab)
// A kind that is not a whole number from 0 to 255 is refused, not cut to one that is (fix 5).
const kind = /a line call's kind is a whole number from 0 to 255/
for (const k of [11.7, 2 ** 32 + 11, -1, NaN, 256, Infinity, '14']) {
  assert.throws(() => a.step(k, openInput('#sessions', value({})), null), kind, `kind ${String(k)}`)
}
await sleep(500)
say('the worker ended, and its server with it')

// 5. The main thread's own server on the same dir, with no take room: every take copied.
startShell(settings)
assert.ok(lineRoom() === null, 'the worker had the room\'s one view')
const orders = await fero('orders', { server: true })
const sets = []
const obj = {}
Object.defineProperty(obj, 'v', { set: (x) => { sets.push(JSON.stringify(x)) }, enumerable: true })
orders.data.connect(obj, 'v')
await orders.set(['k1'], { qty: 2 })
await orders.set(['k2'], { qty: 5 })
const want = JSON.stringify({ k1: { qty: 2 }, k2: { qty: 5 } })
const end = Date.now() + 20_000
while (sets.at(-1) !== want) {
  if (Date.now() > end) throw new Error(`envs: the rows through data: ${sets.at(-1)}`)
  await sleep(5)
}
await orders.destroy()
stopShell()
say('ok')
