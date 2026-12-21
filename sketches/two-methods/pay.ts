// The pay app's crash runs (FRAME.md, item 6): node pay.ts <variant> <times> <out.jsonl>
// For each step a crash can come at, `times` times: nine plain orders and one whose id makes the
// process at that step kill itself there, each paid by two callers at once. The service notes every
// call it gets, so one run gives both answers: charges by key (a service that checks keys) and by
// call (one that does not).
import fs from 'node:fs'
import http from 'node:http'
import os from 'node:os'
import path from 'node:path'
import { type ChildProcess, spawn } from 'node:child_process'
import { apps } from './apps.ts'
import { cluster, sleep, until } from './cluster.ts'

const [variant = 'step', times = '10', out = ''] = process.argv.slice(2)
const calls = new Map<string, number>()
const service = http.createServer((q, r) => {
  const key = new URL(q.url ?? '', 'http://x').searchParams.get('key') as string
  calls.set(key, (calls.get(key) ?? 0) + 1)
  setTimeout(() => { r.end(`r-${key}`) }, 5)
})
await new Promise<void>((ok) => { service.listen(0, '127.0.0.1', ok) })
const died = fs.mkdtempSync(path.join(os.tmpdir(), 'two-methods-died-'))
const env = { DIED: died, SERVICE: `http://127.0.0.1:${(service.address() as { port: number }).port}` }
const port = 49300 + Math.floor(Math.random() * 300) * 3
const c = await cluster({ port, app: 'pay', resource: (apps['pay'] as { resource: string }).resource, deep: false, variant, env })

let worker: ChildProcess | null = null
const work = (): void => {
  const w = spawn(process.execPath, [path.join(import.meta.dirname, 'worker.ts'), String(port)], { stdio: ['ignore', 'ignore', 'inherit'], env: { ...process.env, ...env } })
  worker = w
  // Started again after a moment, as whatever keeps a worker running would.
  w.on('exit', () => { if (worker === w) setTimeout(work, 300) })
}
work()
/** Calls until something answers. */
const sure = async (f: () => PromiseLike<any>): Promise<any> => {
  for (let i = 0; ; i++) { try { return await f() } catch (e) { if (i > 100) throw e; await sleep(200) } }
}
for (const step of ['save', 'derive', 'before', 'after', 'saved']) {
  for (let k = 0; k < Number(times); k++) {
    const ids = Array.from({ length: 10 }, (_, i) => `${i === 5 ? step : 'plain'}-${step}${k}x${i}`)
    await Promise.all(ids.map((id) => sure(() => c.data[id].put({ cents: 100, state: 'new' }))))
    await Promise.all(ids.flatMap((id) => [0, 1].map(() => sure(() => c.data[id].pay()))))
    const began = Date.now()
    let rows: any[] = []
    while (Date.now() - began < 40_000) {
      rows = await Promise.all(ids.map((id) => sure(() => c.data[id].audit())))
      if (rows.every((r) => r.state === 'paid')) break
      await sleep(100)
    }
    // A worker that died after it saved is started again: does it charge once more?
    await sleep(step === 'saved' ? 1500 : 500)
    const hit = fs.existsSync(path.join(died, ids[5] as string))
    fs.appendFileSync(out, `${JSON.stringify({ variant, step, k, hit, paid: rows.filter((r) => r.state === 'paid').length, once: ids.filter((id) => calls.get(id) === 1).length, twice: ids.filter((id) => (calls.get(id) ?? 0) > 1).length, never: ids.filter((id) => !calls.has(id)).length })}\n`)
    for (const n of c.dead()) await c.start(n)
    await until('its groups led', 20, () => c.leader(0) >= 0 && c.leader(1) >= 0)
  }
}
// The charge made inside the method instead, each order paid by two callers at once, and one whose
// server dies after the charge: ten times.
for (let k = 0; k < Number(times); k++) {
  const ids = Array.from({ length: 10 }, (_, i) => `${i === 5 ? 'inside' : 'plain'}-in${k}x${i}`)
  await Promise.all(ids.map((id) => sure(() => c.data[id].put({ cents: 100, state: 'new' }))))
  const said = new Map<string, number>()
  await Promise.all(ids.flatMap((id) => [0, 1].map(async () => {
    for (let i = 0; i < 100; i++) {
      try { await c.data[id].inside(); return } catch (e: any) {
        said.set(e.code, (said.get(e.code) ?? 0) + 1)
        if (e.code === 'threw') return
        await sleep(200)
      }
    }
  })))
  const rows = await Promise.all(ids.map((id) => sure(() => c.data[id].audit())))
  fs.appendFileSync(out, `${JSON.stringify({ variant, step: 'inside', k, hit: fs.existsSync(path.join(died, ids[5] as string)), paid: rows.filter((r) => r.state === 'paid').length, once: ids.filter((id) => calls.get(id) === 1).length, twice: ids.filter((id) => (calls.get(id) ?? 0) > 1).length, never: ids.filter((id) => !calls.has(id)).length, said: Object.fromEntries(said) })}\n`)
  for (const n of c.dead()) await c.start(n)
  await until('its groups led', 20, () => c.leader(0) >= 0 && c.leader(1) >= 0)
}
const w = worker as ChildProcess | null
worker = null
w?.kill('SIGKILL')
await c.stop()
process.exit(0)
