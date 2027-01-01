// A process that runs a client, and when it ends (spec/SHELL.md 2.12): started before its servers,
// idle, with a write in flight, with one that failed unread, and one that only watches. What
// a live client does within a process is live.test.ts's.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { spawn, type ChildProcess } from 'node:child_process'
import { pathToFileURL } from 'node:url'
import { doneServer, freePort } from './done-server.ts'

/**
 * A child Node process that starts the live client, opens `orders` on `address`, prints `opened`
 * once the open resolves, and then runs `last`. `opened` settles at that line, or
 * once the child ends without it. `exited` gives its output, its exit code and how long it ran, or
 * `null` for the code if it had not exited within `ms`.
 */
const client = (address: string, last: string, ms: number): { opened: Promise<void>, exited: Promise<{ code: number | null, out: string, ms: number }>, kill: () => void } => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-client-'))
  const file = path.join(dir, 'client.mjs')
  const src = (f: string): string => JSON.stringify(pathToFileURL(path.join(import.meta.dirname, '..', 'src', f)).href)
  fs.writeFileSync(file, [
    `import { startClient, stopClient } from ${src('live.ts')}`,
    `import { half } from ${src('node.ts')}`,
    `import { open } from ${src('index.ts')}`,
    'startClient(half, \'p\')',
    `const orders = await open('orders', { hosts: ${JSON.stringify(address)} })`,
    'console.log(\'opened\')',
    last,
  ].join('\n'))
  const t0 = performance.now()
  const c = spawn(process.execPath, [file], { stdio: ['ignore', 'pipe', 'pipe'] })
  let out = ''
  const opened = new Promise<void>((ok) => {
    c.stdout.on('data', (b: Buffer) => {
      out += b.toString()
      if (out.includes('opened')) ok()
    })
    c.on('close', () => { ok() })
  })
  c.stderr.on('data', (b: Buffer) => { out += b.toString() })
  const exited = new Promise<{ code: number | null, out: string, ms: number }>((ok) => {
    const timer = setTimeout(() => { ok({ code: null, out, ms: performance.now() - t0 }) }, ms)
    c.on('close', (code) => { clearTimeout(timer); ok({ code, out, ms: performance.now() - t0 }) })
  }).finally(() => { fs.rmSync(dir, { recursive: true, force: true }) })
  return { opened, exited, kill: () => { c.kill('SIGKILL') } }
}

test('a client started with no server up waits, dialing, and its open settles once a server starts 1 s later; then it exits by itself (2.12, "A client started before its servers")', { timeout: 30_000 }, async () => {
  const port = await freePort()
  const c = client(`127.0.0.1:${port}`, 'stopClient()', 10_000)
  let srv: { close: () => void } | null = null
  try {
    await new Promise((ok) => { setTimeout(ok, 1000) })
    srv = await doneServer(port)
    const r = await c.exited
    assert.equal(r.code, 0, `the child exits 0 by itself: code ${r.code} after ${Math.round(r.ms)} ms, its output: ${r.out}`)
    assert.match(r.out, /^opened$/m, 'the open resolved')
    assert.ok(r.ms >= 1000, `the child waited for the server: ${Math.round(r.ms)} ms`)
  } finally {
    c.kill()
    srv?.close()
  }
})

test('an idle client holds no process: its open and a write resolved and nothing waiting, it exits by itself with its server up', { timeout: 30_000 }, async () => {
  const port = await freePort()
  const srv = await doneServer(port)
  const c = client(`127.0.0.1:${port}`, 'await orders.set([\'k\'], 1)', 10_000)
  try {
    await c.opened
    const opened = performance.now()
    const r = await c.exited
    assert.equal(r.code, 0, `the child exits 0 by itself: code ${r.code} after ${Math.round(r.ms)} ms, its output: ${r.out}`)
    assert.match(r.out, /^opened$/m, 'the open resolved')
    const took = Math.round(performance.now() - opened)
    // Well under the lease's next renew, a third of its 10 s, which would let it go too.
    assert.ok(took < 2000, `within 2 s of its open: ${took} ms`)
  } finally {
    c.kill()
    srv.close()
  }
})

test('a write refused with no one reading it is one line, and the process runs on: it holds it no longer than its second, and after a close() no time (error-shape.2)', { timeout: 30_000 }, async () => {
  const port = await freePort()
  const srv = await doneServer(port)
  const failed = 'orders.set([\'\'], 1)\n'
  const line = /^fero: set\(\) on orders\/ failed and nothing read its answer: invalid-key \(refused\): .*$/m
  const cs = [
    client(`127.0.0.1:${port}`, `${failed}setTimeout(() => { console.log('on') }, 1500)`, 10_000),
    client(`127.0.0.1:${port}`, failed, 10_000),
    client(`127.0.0.1:${port}`, `${failed}await orders.close()\nconsole.log('on')`, 10_000),
  ]
  try {
    const [on, last, closed] = await Promise.all(cs.map((c) => c.exited))
    for (const r of [on!, last!, closed!]) {
      assert.equal(r.code, 0, r.out)
      assert.match(r.out, line)
      assert.equal(r.out.match(/failed/g)?.length, 1, r.out)
    }
    assert.ok(on!.out.indexOf('failed') < on!.out.indexOf('\non\n'), 'said at its second, and the timer ran after it')
    assert.ok(closed!.out.indexOf('failed') > closed!.out.indexOf('\non\n'), 'the code after the close() ran first')
  } finally {
    for (const c of cs) c.kill()
    srv.close()
  }
})

test('a write refused at once by a client at rest is said too: it holds the process from its failure on, not from its next tick (error-shape.2)', { timeout: 30_000 }, async () => {
  const port = await freePort()
  const srv = await doneServer(port)
  // At rest nothing holds the process but the timer: once it has run, the failure alone may.
  const c = client(`127.0.0.1:${port}`, 'setTimeout(() => { orders.set([\'\'], 1) }, 250)\n', 10_000)
  try {
    const r = await c.exited
    assert.deepEqual([r.code, /set\(\) on orders\/ failed and nothing read its answer: invalid-key/.test(r.out)], [0, true], r.out)
  } finally {
    c.kill()
    srv.close()
  }
})

/**
 * A server in a child process, at `port`, written here: it answers the client's HELLO and each
 * ask `done`, as `doneServer` does. With `killOnWrite` it ends itself with SIGKILL at the first
 * write it reads, before any answer: a leader killed with a write in flight. It passes over a
 * `CREDIT` (spec/SURFACE.md 5.19 pick 2), as Node does. It answers a `SUB`
 * with an empty picture, and with `pushAfterSub`, 300 ms later a write of row `k` as a `DELTA`
 * on the subscription of its group. Resolves once it listens, with the child.
 */
const serverProc = async (port: number, killOnWrite: boolean, pushAfterSub = false): Promise<ChildProcess> => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-server-'))
  const file = path.join(dir, 'server.mjs')
  const src = (f: string): string => JSON.stringify(pathToFileURL(path.join(import.meta.dirname, '..', 'src', f)).href)
  fs.writeFileSync(file, [
    'import net from \'node:net\'',
    `import { Cutter } from ${src('live.ts')}`,
    `import { ASK, HEAD, HELLO, SUB, beginFrame, readFrame, sealFrame } from ${src('codec/frame.ts')}`,
    `import { readSub } from ${src('codec/flow.ts')}`,
    `import { putDelta, putSnap } from ${src('../test/server-half.ts')}`,
    `import { slotOfStep } from ${src('codec/slot.ts')}`,
    `import { Writer } from ${src('codec/num.ts')}`,
    `import { putHello } from ${src('codec/link.ts')}`,
    `import { readAsk } from ${src('codec/ask.ts')}`,
    `import { putAnswer } from ${src('../test/server-half.ts')}`,
    `const address = '127.0.0.1:${port}'`,
    'const server = net.createServer((s) => {',
    '  s.on(\'error\', () => {})',
    '  const cut = new Cutter()',
    '  s.on(\'data\', (bytes) => {',
    '    for (const f of cut.push(bytes)) {',
    '      const out = new Writer(64)',
    '      beginFrame(out)',
    '      for (const m of readFrame(f).messages) {',
    '        if (m.verb === HELLO) {',
    '          putHello(out, { project: \'p\', version: 1, lowest: 1, role: \'member\', member: new Uint8Array(16).fill(9), disk: new Uint8Array(16), nonce: new Uint8Array(16).fill(7), hashes: [], folds: [] })',
    '          continue',
    '        }',
    '        if (m.verb === SUB) {',
    '          const sub = readSub(m.flags, m.body)',
    '          const place = []',
    '          for (let slot = sub.group * 2048; slot < sub.group * 2048 + 2048; slot++) place.push({ slot, at: { epoch: 0, seq: 0 } })',
    '          putSnap(out, { sub: sub.sub, first: true, last: true, place, at: { epoch: 0, index: 0, count: 0 }, rows: [] })',
    `          if (${JSON.stringify(pushAfterSub)} && sub.group === (slotOfStep('k') < 2048 ? 0 : 1)) {`,
    '            setTimeout(() => {',
    '              const d = new Writer(64)',
    '              beginFrame(d)',
    '              const change = { type: \'update\', rows: [\'k\'], path: [], at: null, value: 7 }',
    '              const rec = { seq: 1, more: new Uint8Array(0), body: { kind: \'change\', numbers: { stream: 1n, number: 1, floor: 0 }, change }, tail: new Uint8Array(0) }',
    '              putDelta(d, { sub: sub.sub, touched: [{ slot: slotOfStep(\'k\'), at: { epoch: 0, seq: 1 } }], whole: true, runs: [{ timeStep: 0, index: 1, records: [rec] }] })',
    '              sealFrame(d)',
    '              s.write(d.copy())',
    '            }, 300)',
    '          }',
    '          continue',
    '        }',
    '        if (m.verb !== ASK) continue',
    '        const a = readAsk(m.flags, m.body)',
    `        if (a.kind === 'write' && ${JSON.stringify(killOnWrite)}) process.kill(process.pid, 'SIGKILL')`,
    '        const check = a.check === null ? null : {',
    '          resource: new Uint8Array(16).fill(a.check.name.length), version: 1, incarnation: 1,',
    '          layout: [{ first: 0, len: 2048, group: 0 }, { first: 2048, len: 2048, group: 1 }],',
    '          groups: [0, 1].map((number) => ({ number, incarnation: 1, members: [{ peer: 1n, id: new Uint8Array(16).fill(1), address }], leader: 0 })), shape: 0,',
    '        }',
    '        const write = a.kind === \'write\'',
    '        putAnswer(out, { ask: a.ask, stage: 0, code: 0, version: write ? { epoch: 0, seq: 1 + a.ask } : null, skipped: false, retryAfter: null, where: null, current: null, reason: null, result: null, check, home: null })',
    '      }',
    // A frame of the client's CREDITs alone gets no answer: a frame holds a message or more.
    '      if (out.n === HEAD) continue',
    '      sealFrame(out)',
    '      s.write(out.copy())',
    '    }',
    '  })',
    '})',
    `server.listen(${port}, '127.0.0.1', () => { console.log('listening') })`,
  ].join('\n'))
  const c = spawn(process.execPath, [file], { stdio: ['ignore', 'pipe', 'pipe'] })
  c.on('close', () => { fs.rmSync(dir, { recursive: true, force: true }) })
  await new Promise<void>((ok, no) => {
    c.stdout.on('data', (b: Buffer) => { if (b.toString().includes('listening')) ok() })
    c.on('close', () => { no(new Error('the server child ended before it listened')) })
  })
  return c
}

test('a client awaiting a write while its one server is killed by SIGKILL and started again 1 s later: the write settles and the child exits 0 (2.12, "A client started before its servers"; app-test finding 1)', { timeout: 30_000 }, async () => {
  const port = await freePort()
  const first = await serverProc(port, true)
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-client-'))
  const file = path.join(dir, 'client.mjs')
  const src = (f: string): string => JSON.stringify(pathToFileURL(path.join(import.meta.dirname, '..', 'src', f)).href)
  fs.writeFileSync(file, [
    `import { startClient, stopClient } from ${src('live.ts')}`,
    `import { half } from ${src('node.ts')}`,
    `import { open } from ${src('index.ts')}`,
    'startClient(half, \'p\')',
    `const orders = await open('orders', { hosts: ${JSON.stringify(`127.0.0.1:${port}`)} })`,
    'console.log(\'opened\')',
    // The one thing the script does: await a write. Nothing else holds the process.
    'await orders.set([\'k\'], 1)',
    'console.log(\'wrote\')',
    'stopClient()',
  ].join('\n'))
  const t0 = performance.now()
  const c = spawn(process.execPath, [file], { stdio: ['ignore', 'pipe', 'pipe'] })
  let out = ''
  c.stdout.on('data', (b: Buffer) => { out += b.toString() })
  c.stderr.on('data', (b: Buffer) => { out += b.toString() })
  const exited = new Promise<{ code: number | null }>((ok) => {
    const timer = setTimeout(() => { ok({ code: null }) }, 15_000)
    c.on('close', (code) => { clearTimeout(timer); ok({ code }) })
  })
  let second: ChildProcess | null = null
  try {
    // The first server ends itself at the write. A second one listens 1 s later.
    await new Promise<void>((ok) => { first.on('close', () => { ok() }) })
    await new Promise((ok) => { setTimeout(ok, 1000) })
    second = await serverProc(port, false)
    const r = await exited
    const ms = Math.round(performance.now() - t0)
    assert.equal(r.code, 0, `the child exits 0 by itself: code ${r.code} after ${ms} ms, its output: ${out}`)
    assert.match(out, /^wrote$/m, `the write settled: ${out}`)
  } finally {
    c.kill('SIGKILL')
    first.kill('SIGKILL')
    second?.kill('SIGKILL')
    fs.rmSync(dir, { recursive: true, force: true })
  }
})

/**
 * A child Node process that only watches: it starts the live client, opens `orders` on `address`,
 * calls `connect()` on it and prints `watching`; it prints `value <json>` for each call of the
 * watch. Once row `k` reads 7 it ends the watch (`disconnect()`), or stops the client (`stop`).
 */
const watcher = (address: string, end: 'disconnect' | 'stop'): { exited: Promise<{ code: number | null, out: string, ms: number }>, kill: () => void, saw: (what: RegExp) => Promise<void> } => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-watch-'))
  const file = path.join(dir, 'watch.mjs')
  const src = (f: string): string => JSON.stringify(pathToFileURL(path.join(import.meta.dirname, '..', 'src', f)).href)
  fs.writeFileSync(file, [
    `import { startClient, stopClient } from ${src('live.ts')}`,
    `import { half } from ${src('node.ts')}`,
    `import { open } from ${src('index.ts')}`,
    'startClient(half, \'p\')',
    `const orders = await open('orders', { hosts: ${JSON.stringify(address)} })`,
    'let h',
    'h = orders.data.connect((v) => {',
    '  console.log(\'value \' + JSON.stringify(v))',
    `  if (v !== undefined && v !== null && v.k === 7) { ${end === 'stop' ? 'stopClient()' : 'h.disconnect()'} }`,
    '})',
    'console.log(\'watching\')',
  ].join('\n'))
  const t0 = performance.now()
  const c = spawn(process.execPath, [file], { stdio: ['ignore', 'pipe', 'pipe'] })
  let out = ''
  const waiting: { what: RegExp, ok: () => void }[] = []
  const take = (b: Buffer): void => {
    out += b.toString()
    for (const w of [...waiting]) if (w.what.test(out)) { waiting.splice(waiting.indexOf(w), 1); w.ok() }
  }
  c.stdout.on('data', take)
  c.stderr.on('data', take)
  const exited = new Promise<{ code: number | null, out: string, ms: number }>((ok) => {
    const timer = setTimeout(() => { ok({ code: null, out, ms: performance.now() - t0 }) }, 20_000)
    c.on('close', (code) => { clearTimeout(timer); ok({ code, out, ms: performance.now() - t0 }) })
  }).finally(() => { fs.rmSync(dir, { recursive: true, force: true }) })
  const saw = (what: RegExp): Promise<void> => new Promise((ok, no) => {
    if (what.test(out)) ok()
    else {
      waiting.push({ what, ok })
      setTimeout(() => { no(new Error(`the child never printed ${what}: ${out}`)) }, 10_000).unref()
    }
  })
  return { exited, kill: () => { c.kill('SIGKILL') }, saw }
}

test('a client that only watches, its one server killed by SIGKILL and started again 1 s later, stays alive and its watch gets a write made after the restart (2.12, "An open connect() holds its process until it ends")', { timeout: 40_000 }, async () => {
  const port = await freePort()
  const first = await serverProc(port, false)
  const w = watcher(`127.0.0.1:${port}`, 'stop')
  let second: ChildProcess | null = null
  try {
    await w.saw(/^watching$/m)
    // The link drops with nothing else waiting: only the open watch holds the process.
    first.kill('SIGKILL')
    await new Promise<void>((ok) => { first.on('close', () => { ok() }) })
    await new Promise((ok) => { setTimeout(ok, 1000) })
    second = await serverProc(port, false, true)
    const r = await w.exited
    assert.match(r.out, /^value \{"k":7\}$/m, `the watch saw the write made after the restart, code ${r.code} after ${Math.round(r.ms)} ms, its output: ${r.out}`)
    assert.equal(r.code, 0, `the child exits 0 by itself once it stops its client: code ${r.code}, its output: ${r.out}`)
  } finally {
    w.kill()
    first.kill('SIGKILL')
    second?.kill('SIGKILL')
  }
})

test('a watch ended by disconnect() lets the process exit, its server up (2.12)', { timeout: 40_000 }, async () => {
  const port = await freePort()
  const srv = await serverProc(port, false, true)
  const w = watcher(`127.0.0.1:${port}`, 'disconnect')
  try {
    const r = await w.exited
    assert.match(r.out, /^value \{"k":7\}$/m)
    assert.equal(r.code, 0, `the child exits 0 by itself: code ${r.code} after ${Math.round(r.ms)} ms, its output: ${r.out}`)
  } finally {
    w.kill()
    srv.kill('SIGKILL')
  }
})
