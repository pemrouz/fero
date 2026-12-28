// A handler that waits for something outside fero, a timer, on a live server with nothing else to
// do (spec/SHELL.md 2.8, the live main thread): what it hands the main thread after the wait, a
// write, a batch or its end, is made outside any step, and asks the shell for one. So its caller is
// answered soon after the wait, not at whatever wakes the server next. One server of one host in
// this process, over the addon (one a process, so a file of its own), and a client on a socket.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fero } from '../index.ts'
import type { Ctx } from '../run.ts'
import { port, until } from './real.ts'

const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-outside-'))
let stop: (() => void) | null = null
after(() => {
  try { stop?.() } catch { /* stopped */ }
  fs.rmSync(scratch, { recursive: true, force: true })
})

/** What each handler waits for outside fero, in ms. */
const WAIT_MS = 20
/**
 * The longest a call may take, in ms. Its own part is the wait, a step, the journal's flush and two
 * hops on loopback, about 25 ms here; without the step it asks for, the answer waits for the
 * server's next wake, over a second on a quiet server. 200 ms leaves a loaded box room and is still
 * five times shorter than that.
 */
const BOUND_MS = 200
/** How long the server is left with nothing to do before each call, in ms. */
const QUIET_MS = 400

const sleep = (ms: number): Promise<void> => new Promise((ok) => { setTimeout(ok, ms) })
interface At { set(v: unknown): PromiseLike<unknown> }
const at = (ctx: Ctx): At => ctx.at as At

test('a handler that awaits a 20 ms timer, then writes, batches or ends, is answered within 200 ms on a quiet server (spec/SHELL.md 2.8)', { timeout: 120_000 }, async (t) => {
  const host = `127.0.0.1:${await port()}`
  // Inside the scratch folder, so its store (beside the dir, HEAL 2.3) goes with the folder: a
  // store a run leaves behind holds the names, and the next run's dir would adopt their ids.
  const dir = path.join(scratch, 'outside', 'm0')
  fs.mkdirSync(dir, { recursive: true })
  const s = await fero.server({ project: 'outside-test', hosts: [host], me: 0, dir })
  stop = () => { s.stop() }
  await fero('orders', {
    server: true,
    methods: {
      // Its write and its end both come after the wait: the write is not waited for.
      both: async (n: unknown, ctx: Ctx) => {
        await sleep(WAIT_MS)
        at(ctx).set({ n }).then(() => {}, () => {})
        return 'both'
      },
      // Its write comes after the wait, its end in the turn that takes the write's answer.
      write: async (n: unknown, ctx: Ctx) => {
        await sleep(WAIT_MS)
        await at(ctx).set({ n })
        return 'write'
      },
      // A batch after the wait, then its end in the turn of its answers.
      bulk: async (n: unknown, ctx: Ctx) => {
        await sleep(WAIT_MS)
        await ctx.batch([{ key: ['o1', 'a'], value: n }, { key: ['o1', 'b'], value: n }])
        return 'bulk'
      },
      // Nothing but its end after the wait.
      end: async () => {
        await sleep(WAIT_MS)
        return 'end'
      },
    },
  })
  await until('both groups led here', () => s.health().groups.filter((g) => g.name === 'orders' && g.role === 'leads').length === 2)
  const l = await fero.connect('outside-test')
  stop = () => { l.close(); s.stop() }
  const orders = await fero('orders', { hosts: host }) as unknown as { data: Record<string, Record<string, (arg: unknown) => PromiseLike<unknown>>> }
  const row = orders.data['o1'] as Record<string, (arg: unknown) => PromiseLike<unknown>>
  // A first call, untimed: the client's open and the life's first steps are not what is read.
  assert.equal(await row['end']?.(0), 'end')
  const took: Record<string, number[]> = {}
  for (let k = 1; k <= 3; k++) {
    for (const m of ['both', 'write', 'bulk', 'end']) {
      await sleep(QUIET_MS)
      const at0 = performance.now()
      assert.equal(await row[m]?.(k), m)
      ;(took[m] ??= []).push(Math.round(performance.now() - at0))
    }
  }
  t.diagnostic(`ms: ${JSON.stringify(took)}`)
  const slow = Object.entries(took).filter(([, ms]) => ms.some((x) => x > BOUND_MS))
  assert.deepEqual(slow, [], `each call within ${BOUND_MS} ms; took ${JSON.stringify(took)}`)
  l.close()
  s.stop()
  stop = null
})
