// A server whose process ends with no stop (spec/SHELL.md 2.8 and 2.9; spec/SURFACE.md 2.14, "The
// last call"): a handler's throw that nothing catches, from a timer it set, and a plain
// `process.exit()` from one. Each ends the process a few ms after its call came, well inside the
// 200 ms a quiet kernel thread keeps its tape's buffer. The tape the dir keeps still holds that
// call, as it came and with the write it handed in, as `io`'s example `trace` reads the dir: the
// shell stops the server on the process's `exit`. The server runs in a child process, a whole
// script written to a scratch folder, as a reader's `node server.ts` is.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fero } from '../index.ts'
import { port, repo, until } from './real.ts'

const built = spawnSync('cargo', ['build', '-q', '--release', '-p', 'io', '--example', 'trace'], { cwd: repo, stdio: 'inherit' })
if (built.status !== 0) throw new Error('cargo build -p io --example trace failed')
const TRACE = path.join(repo, 'target', 'release', 'examples', 'trace')

const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-exit-'))
after(() => { fs.rmSync(scratch, { recursive: true, force: true }) })

/** The server: `orders` with `place`, a write, and `end`, which writes and then ends its process from a timer as `how` says. */
const SERVER = path.join(scratch, 'server.ts')
fs.writeFileSync(SERVER, `import { fero } from ${JSON.stringify(path.join(import.meta.dirname, '..', 'index.ts'))}
const [dir, host] = process.argv.slice(2)
await fero.server({ project: 'exit-test', hosts: [host], me: 0, dir })
await fero('orders', { server: true, methods: {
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
    let link: { close(): void } | null = null
    try {
      await until('the server up', () => child.out.includes('up'), 60_000)
      link = await fero.connect('exit-test')
      const orders = await fero('orders', { hosts: host }) as unknown as { data: Record<string, Record<string, (arg: unknown) => PromiseLike<unknown>>> }
      for (let k = 0; k < 5; k++) assert.equal(await orders.data[`o${k}`]?.['place']?.(k), k)
      // Marks no other input holds: the call's own argument, and the value it writes.
      const marks = { how, call: `call-${how}-${process.pid}`, words: `words-${how}-${process.pid}` }
      orders.data['o1']?.['end']?.(marks).then(() => {}, () => {})
      assert.equal(await child.exited, how === 'throw' ? 1 : 7, 'the process ends as Node.js ends it')
      link.close()
      link = null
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
      link?.close()
      try { process.kill(child.pid, 'SIGKILL') } catch { /* ended */ }
    }
  })
}
