// What reading the past costs an app (spec/PAST.md, "The costs"): a past of a row beside a plain
// `get()` of it, a window of 1,000 commits, a step, and a room in a long log.
//
//   node --experimental-strip-types --no-warnings perf/past/bench.ts
//
// A server of its own process in a folder made for the run, and a client here with no link, so each
// `get()` is a trip. Three bars, each on the middle of its readings: a past of a row, at its last
// write and before it, at most twice the `get()`; 6 µs a commit of a window of 1,000, from the call
// to the value; 1 µs a step. The room's has none: it reads its group's log from the beginning, 64
// MiB of other rows, until a past reads from saved rows. Run it alone on a quiet machine, with the
// addon built (`FERO_ADDON` names another).
import { spawn } from 'node:child_process'
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { fero } from '../../server/index.ts'

interface Order { status: string, total: number, note: string }
interface Message { by: string, text: string }
const SELF = fileURLToPath(import.meta.url), ROWS = 1_000, READS = 2_000, WINDOW = 1_000, LOG = 64 * 2 ** 20
const MOST = { past: 2, commit: 6, step: 1 }

if (process.argv[2] === 'server') {
  await fero<Order>('orders', { server: true })
  await fero.of<Message>()('chat', { server: true, rows: 'grouped' })
  process.send?.('up')
} else {
  const dir = mkdtempSync(join(tmpdir(), 'fero-past-'))
  writeFileSync(join(dir, 'package.json'), '{ "name": "past", "type": "module" }')
  process.chdir(dir)
  const server = spawn(process.execPath, ['--experimental-strip-types', '--no-warnings', SELF, 'server'], { cwd: dir, stdio: ['ignore', 'inherit', 'inherit', 'ipc'] })
  const done = new Promise((r) => server.once('exit', r))
  const middle = (took: number[]): number => took.sort((a, b) => a - b)[took.length >> 1]!
  const ms = async (f: () => PromiseLike<unknown>): Promise<number> => {
    const t = performance.now()
    await f()
    return performance.now() - t
  }
  let red = false
  const bar = (what: string, got: number, most: number, unit: string): void => {
    if (got > most) red = true
    console.log(`${got <= most ? 'ok' : 'FAIL'} ${what}: ${got.toFixed(2)} ${unit}, at most ${most}`)
  }
  try {
    await new Promise((r) => server.once('message', r))
    const orders = await fero<Order>('orders'), chat = await fero<Message>('chat', { rows: 'grouped' })
    const version: string[] = []
    const order = (i: number, total: number): Order => ({ status: 'open', total, note: `order ${i}` })
    for (let i = 0; i < ROWS; i++) await orders.data[`o${i}`]!.set(order(i, 0))
    for (let i = 0; i < ROWS; i++) version[i] = (await orders.data[`o${i}`]!.total.set(i)).version!

    const reads: [string, (i: number) => PromiseLike<unknown>][] = [
      ['a get()', (i) => orders.data[`o${i}`]!.get()],
      ['a past at a write', (i) => orders.data[`o${i}`]!.past(version[i]!)],
      ['a past before the last write', (i) => orders.data[`o${i}`]!.past(-1)],
    ]
    const took = reads.map(() => [] as number[])
    for (let n = -200; n < READS; n++) {
      for (const [k, [, read]] of reads.entries()) {
        const one = await ms(() => read((n + 200) * 7 % ROWS))
        if (n >= 0) took[k]!.push(one)
      }
    }
    const [get, ...pasts] = took.map(middle) as [number, number, number]
    console.log(`${reads.map(([what], k) => `${what} ${[get, ...pasts][k]!.toFixed(3)} ms`).join(', ')}, at the middle of ${READS}`)
    for (const [k, p] of pasts.entries()) bar(`${reads[k + 1]![0]} beside a get()`, p / get, MOST.past, 'times')

    // One at a time: writes logged together are one commit.
    for (let i = 0; i < WINDOW; i++) await orders.data.busy!.set(order(i, i))
    const windows: number[] = [], steps: number[] = []
    for (let n = 0; n < 40; n++) {
      const t = performance.now()
      const was = await orders.data.busy!.past(-WINDOW, { to: 'latest' })
      if (n >= 10) windows.push((performance.now() - t) * 1_000 / WINDOW)
      const s = performance.now()
      let at: typeof was | undefined = was, count = 0
      while ((at = at.step(1)) !== undefined) count++
      if (count !== WINDOW) throw new Error(`${count} steps`)
      if (n >= 10) steps.push((performance.now() - s) * 1_000 / WINDOW)
    }
    bar(`a window of ${WINDOW} commits, each`, middle(windows), MOST.commit, 'µs')
    bar('a step', middle(steps), MOST.step, 'µs')

    const room = chat.data.general!
    for (let i = 0; i < 100; i++) await room[`m${i}`]!.set({ by: 'ada', text: `hello ${i}` })
    const read = (): Promise<number> => ms(() => room.past('latest'))
    const readings = async (n: number): Promise<number[]> => { const all: number[] = []; while (all.length < n) all.push(await read()); return all }
    const short = middle(await readings(50))
    const text = 'x'.repeat(4_000)
    for (let sent = 0, n = 0; sent < 2 * LOG; n += 64) {
      await Promise.all(Array.from({ length: 64 }, (_, i) => chat.data[`r${(n + i) % 512}`]!.m1!.set({ by: 'bob', text })))
      sent += 64 * text.length
    }
    const long = await readings(5)
    console.log(`a past of a room of 100 rows: ${short.toFixed(2)} ms in a log of nothing else, ${middle(long).toFixed(0)} ms in one of 64 MiB beside it; no bar`)
    await orders.close()
    await chat.close()
  } finally {
    server.kill('SIGTERM')
    await done
    rmSync(dir, { recursive: true, force: true })
  }
  if (red) process.exitCode = 1
}
