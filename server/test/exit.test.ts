// A server whose process ends with no stop (spec/SHELL.md 2.8 and 2.9; spec/SURFACE.md 2.14, "The
// last call"): a handler's throw that nothing catches, from a timer it set, and a plain
// `process.exit()` from one. Each ends the process a few ms after its call came, well inside the
// 200 ms a quiet kernel thread keeps its tape's buffer. The tape the dir keeps still holds that
// call, as it came and with the write it handed in, as `io`'s example `trace` reads the dir: the
// shell stops the server on the process's `exit`. And the two ends an app has (2.12): its last
// `close()`, after which the process ends by itself, and Ctrl-C (`open.7`). The server runs in a
// child process, a whole script written to a scratch folder, as a reader's `node server.ts` is.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import { spawn, spawnSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fero, type ServerOpened } from '../index.ts'
import { endAll, port, repo, until } from './real.ts'

const built = spawnSync('cargo', ['build', '-q', '--release', '-p', 'io', '--example', 'trace'], { cwd: repo, stdio: 'inherit' })
if (built.status !== 0) throw new Error('cargo build -p io --example trace failed')
const TRACE = path.join(repo, 'target', 'release', 'examples', 'trace')

const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-exit-'))
after(() => { fs.rmSync(scratch, { recursive: true, force: true }) })

/** The server: `orders` with `place`, a write, and `end`, which writes and then ends its process from a timer as `how` says. */
const SERVER = path.join(scratch, 'server.ts')
fs.writeFileSync(SERVER, `import { fero } from ${JSON.stringify(path.join(import.meta.dirname, '..', 'index.ts'))}
const [dir, host] = process.argv.slice(2)
await fero('orders', { server: true, project: 'exit-test', hosts: [host], me: 0, dir, methods: {
  place: (n, ctx) => { ctx.at.set({ n }).then(() => {}, () => {}); return n },
  end: (marks, ctx) => {
    ctx.at.set({ words: marks.words }).then(() => {}, () => {})
    setTimeout(() => { if (marks.how === 'throw') throw new Error('nothing catches this'); process.exit(7) }, 10)
    return new Promise(() => {})
  },
} })
console.log('up')
`)

for (const how of ['throw', 'exit'] as const) {
  test(`a handler's ${how === 'throw' ? 'throw that nothing catches' : 'process.exit()'}, from a timer, ends its server's process, and the tape it leaves holds that call and its write`, { timeout: 120_000 }, async () => {
    // A folder of its own each, so a store of its own (beside the dir, HEAL 2.3): the other row's
    // store holds `orders`, and a dir of that store would adopt its id and wait for its copies.
    const dir = path.join(scratch, how, 'dir')
    fs.mkdirSync(dir, { recursive: true })
    const host = `127.0.0.1:${await port()}`
    const child = fero.spawn(SERVER, [dir, host])
    try {
      await until('the server up', () => child.out.includes('up'), 60_000)
      const orders = await fero('orders', { hosts: host, project: 'exit-test' }) as unknown as { data: Record<string, Record<string, (arg: unknown) => PromiseLike<unknown>>> }
      for (let k = 0; k < 5; k++) assert.equal(await orders.data[`o${k}`]?.['place']?.(k), k)
      // Marks no other input holds: the call's own argument, and the value it writes.
      const marks = { how, call: `call-${how}-${process.pid}`, words: `words-${how}-${process.pid}` }
      orders.data['o1']?.['end']?.(marks).then(() => {}, () => {})
      assert.equal(await child.exited, how === 'throw' ? 1 : 7, 'the process ends as Node.js ends it')
      endAll()
      const out = path.join(scratch, `trace-${how}`)
      const t = spawnSync(TRACE, ['--out', out, dir], { encoding: 'utf8' })
      assert.equal(t.status, 0, t.stdout + t.stderr)
      assert.match(t.stdout, /^ok trace: 1 servers, 1 lives, \d+ threads, 0 gaps$/m, 'every thread of the life replays the same')
      const files = fs.readdirSync(path.join(out, 's0'))
      const tapes = files.filter((f) => f.endsWith('.tape')).map((f) => fs.readFileSync(path.join(out, 's0', f)))
      assert.ok(tapes.some((b) => b.includes(marks.call)), 'the call is on the tape, as its ask came')
      assert.ok(tapes.some((b) => b.includes(marks.words)), 'its write is on the tape, as it was handed in')
      assert.deepEqual(files.filter((f) => f.endsWith('.end')), [], 'no tape lost its end')
    } finally {
      endAll()
      try { process.kill(child.pid, 'SIGKILL') } catch { /* ended */ }
    }
  })
}

/** A server that says `up`, then, a line at a time, what `more` prints. */
const script = (name: string, more: string): string => {
  const file = path.join(scratch, `${name}.ts`)
  fs.writeFileSync(file, `import { fero } from ${JSON.stringify(path.join(import.meta.dirname, '..', 'index.ts'))}
const [dir, host] = process.argv.slice(2)
const orders = await fero('orders', { server: true, project: 'exit-test', hosts: [host], me: 0, dir })
await orders.set(['k'], 1)
${more}
console.log('up')
`)
  return file
}
/** Runs it, sends it `signal` once it is up, and gives its exit code, or `null` when it has not ended within 10 s. */
const run = async (file: string, signal: NodeJS.Signals | null): Promise<{ code: number | null, out: string[], dir: string }> => {
  const dir = fs.mkdtempSync(path.join(scratch, 'd-'))
  const child = spawn(process.execPath, ['--no-warnings', file, dir, `127.0.0.1:${await port()}`], { stdio: ['ignore', 'pipe', 'inherit'] })
  let out = ''
  child.stdout.on('data', (b: Buffer) => { out += b.toString() })
  const exited = new Promise<number | null>((ok) => { child.once('exit', ok) })
  await until('up', () => out.includes('up\n'))
  if (signal !== null) child.kill(signal)
  const code = await Promise.race([exited, new Promise<null>((ok) => { setTimeout(() => { ok(null) }, 10_000).unref() })])
  child.kill('SIGKILL')
  return { code, out: out.trim().split('\n'), dir }
}
/** Whether the server's stop was clean: its dir's journal says so, and so the next start waits for no lease. */
const clean = async (dir: string): Promise<boolean> => {
  const host = `127.0.0.1:${await port()}`
  const t0 = performance.now()
  const orders = await fero('orders', { server: true, project: 'exit-test', hosts: [host], me: 0, dir }) as ServerOpened
  await orders.set(['k'], 2)
  await orders.close()
  return performance.now() - t0 < 5_000
}

test('the last close lets the server\'s process end by itself', { timeout: 60_000 }, async () => {
  const r = await run(script('last', 'await orders.close()'), null)
  assert.equal(r.code, 0)
  assert.ok(await clean(r.dir))
})

for (const signal of ['SIGINT', 'SIGTERM'] as const) {
  test(`${signal} stops the server cleanly and ends its process with 0 (open.7)`, { timeout: 60_000 }, async () => {
    const r = await run(script('signal', ''), signal)
    assert.equal(r.code, 0)
    assert.ok(await clean(r.dir))
  })
}

test('an app that listens for the signal ends its process itself, after a write of its own, and the server still stops cleanly (open.7)', { timeout: 60_000 }, async () => {
  const r = await run(script('own', `process.on('SIGINT', async () => { await orders.set(['last'], 1); console.log('wrote'); process.exit(3) })`), 'SIGINT')
  assert.deepEqual([r.code, r.out], [3, ['up', 'wrote']])
  assert.ok(await clean(r.dir))
})
