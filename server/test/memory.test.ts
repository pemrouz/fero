// The memory guard in a process of its own (spec/MEMORY.md, check M3): more rows than it may hold.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fero } from '../index.ts'
import { endAll, port } from './real.ts'

// What this machine's variables say is no part of this test.
for (const k of ['FERO_HOSTS', 'FERO_PROJECT', 'FERO_RENDEZVOUS', 'FERO_RUN', 'FERO_MEMORY']) Reflect.deleteProperty(process.env, k)
const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-memory-'))
after(() => { fs.rmSync(scratch, { recursive: true, force: true }) })
const INDEX = JSON.stringify(path.join(import.meta.dirname, '../index.ts'))
const ROWS = 300_000

/** One server of `small` and `big`. */
const SERVER = path.join(scratch, 'server.ts')
fs.writeFileSync(SERVER, `import { fero } from ${INDEX}
const [dir, host] = process.argv.slice(2)
for (const name of ['small', 'big']) await fero(name, { server: true, project: 'memory-test', hosts: [host], me: 0, dir })
`)

/**
 * An app that holds all of `small`, and then all of `big`, as an open's hold and then as a link, with `first` before them: a link on `big` while it grows, and garbage of the app's own.
 */
const APP = path.join(scratch, 'app.ts')
fs.writeFileSync(APP, `import { fero } from ${INDEX}
const [host, memory, first] = process.argv.slice(2)
const how = { hosts: [host], project: 'memory-test', ...(memory === '' ? {} : { memory }) }
const count = (rows) => Object.keys(rows).length
const ending = (link) => link.closed.then(() => null, (e) => e)
const small = await fero('small', { ...how, hold: 'all' })
const held = small.data.connect()
await held.ready
const big = await fero('big', how)
if (first === 'grows') {
  const all = big.data.connect()
  await all.ready
  let made = []
  const churn = setInterval(() => { made = Array.from({ length: 50_000 }, (_, k) => ({ k })) }, 20)
  console.log('ready')
  await ending(all)
  clearInterval(churn)
}
const no = await fero('big', { ...how, hold: 'all' }).then(() => null, (e) => e)
const closed = await ending(big.data.connect())
await big.data.r7.open.set(false)
const one = await big.data.r7.get()
console.log(JSON.stringify({ code: no?.code, message: no?.message, again: closed?.code, small: count(held.value), one: one.open }))
await Promise.all([small.close(), big.close()])
`)

interface Came { readonly code?: string, readonly message: string, readonly again?: string, readonly small: number, readonly one: boolean }

/** An app in a process of its own, started with `flags`: once it is ready to grow, and what came of it. */
const run = (flags: readonly string[], ...args: string[]): { ready: Promise<void>, came: Promise<Came> } => {
  const p = spawn(process.execPath, [...flags, '--experimental-strip-types', '--no-warnings', APP, ...args], { stdio: ['ignore', 'pipe', 'pipe'] })
  let out = '', err = ''
  p.stderr.on('data', (b: Buffer) => { err += b.toString() })
  const came = new Promise<Came>((ok, no) => {
    p.on('close', (code, signal) => {
      if (code === 0) ok(JSON.parse(out.trim().split('\n').at(-1) as string) as Came)
      else no(new Error(`the app ended ${signal ?? code}: ${err.slice(-2_000)}`))
    })
  })
  const ready = new Promise<void>((ok) => { p.stdout.on('data', (b: Buffer) => { out += b.toString(); if (out.startsWith('ready')) ok() }) })
  return { ready: Promise.race([ready, came.then(() => {})]), came }
}

test('an app holds more rows than its memory has room for, as they come and as it opens: it is told, and goes on with what fits; with no memory given, where Node would have ended the process', { timeout: 240_000 }, async () => {
  const host = `127.0.0.1:${await port()}`, dir = path.join(scratch, 'd', 'm0')
  fs.mkdirSync(dir, { recursive: true })
  const server = fero.spawn(SERVER, [dir, host])
  const fill = async (name: string, n: number): Promise<void> => {
    const f = await fero(name, { hosts: [host], project: 'memory-test' })
    for (let at = 0; at < n; at += 500) {
      await Promise.all(Array.from({ length: 500 }, (_, i) => f.data[`r${at + i}`]!.set({ id: at + i, name: `customer ${at + i}`, city: `town ${i % 100}`, price: i / 7, open: true })))
    }
  }
  try {
    await fill('small', 1_000)
    const grows = run(['--max-old-space-size=80'], host, '', 'grows')
    await grows.ready
    await fill('big', ROWS)
    const heap = [await grows.came, await run(['--max-old-space-size=80'], host, '').came]
    for (const c of heap) assert.match(c.message, /JavaScript heap is at \d+ MB of the 80 MB Node gives it/)
    const key = await run([], host, '160MB').came
    assert.match(key.message, /this process uses \d+ MB of its 160 MB/)
    for (const c of [...heap, key]) assert.deepEqual([c.code, c.again, c.small, c.one], ['not-held', 'not-held', 1_000, false])
  } finally {
    endAll()
    await server.stop()
  }
})
