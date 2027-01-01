// What a read of a room costs an app beside a read of one row as large (spec/GROUPED.md, "The
// costs"): a room's `get()` at 100 rows in a group of 100,000 takes at most twice as long as the
// `get()` of a row that holds the same 100.
//
//   node --experimental-strip-types --no-warnings perf/rooms/bench.ts
//
// A server of its own process in a folder made for the run, and a client here with no link, so
// each `get()` is a trip: a room, a row of a room, and a row, in turn, another key each time. The
// bar is on the median of 2,000 of each. Run it alone on a quiet machine, with the addon built
// (`FERO_ADDON` names another).
import { spawn } from 'node:child_process'
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { fero } from '../../server/index.ts'

interface Message { by: string, text: string }
const SELF = fileURLToPath(import.meta.url), ROOMS = 2_000, ROWS = 100, READS = 2_000
const MOST = 2

if (process.argv[2] === 'server') {
  await fero.of<Message>()('chat', { server: true, rows: 'grouped' })
  await fero.of<Record<string, Message>>()('page', { server: true })
  process.send?.('up')
} else {
  const dir = mkdtempSync(join(tmpdir(), 'fero-rooms-'))
  writeFileSync(join(dir, 'package.json'), '{ "name": "rooms", "type": "module" }')
  process.chdir(dir)
  const server = spawn(process.execPath, ['--experimental-strip-types', '--no-warnings', SELF, 'server'], { cwd: dir, stdio: ['ignore', 'inherit', 'inherit', 'ipc'] })
  const done = new Promise((r) => server.once('exit', r))
  try {
    await new Promise((r) => server.once('message', r))
    const chat = await fero<Message>('chat', { rows: 'grouped' }), page = await fero<Record<string, Message>>('page')
    const rows = (k: number): Record<string, Message> => Object.fromEntries(Array.from({ length: ROWS }, (_, i) => [`m${i}`, { by: `user${(k + i) % 50}`, text: `hello ${i}` }]))
    for (let from = 0; from < ROOMS; from += 50) {
      await Promise.all(Array.from({ length: 50 }, async (_, i) => { await chat.data[`r${from + i}`]!.set(rows(from + i)); await page.set([`r${from + i}`], rows(from + i)) }))
    }
    const reads: Record<string, (k: string) => PromiseLike<unknown>> = {
      'a room of 100 rows': (k) => chat.data[k]!.get(),
      'one row of it': (k) => chat.data[k]!.m7!.get(),
      'a row that holds the 100': (k) => page.data[k]!.get(),
    }
    const took = Object.keys(reads).map(() => [] as number[])
    for (let n = -200; n < READS; n++) {
      for (const [i, read] of Object.values(reads).entries()) {
        const k = `r${(n + 200) * 7 % ROOMS}`
        const t = performance.now()
        if (await read(k) === undefined) throw new Error(`no ${k}`)
        if (n >= 0) took[i]!.push(performance.now() - t)
      }
    }
    const mid = took.map((all) => all.sort((a, b) => a - b)[READS / 2]!)
    for (const [i, what] of Object.keys(reads).entries()) console.log(`${what}: ${mid[i]!.toFixed(3)} ms at the middle, ${took[i]![Math.ceil(READS * 0.99) - 1]!.toFixed(3)} at the 99th percentile`)
    const ratio = mid[0]! / mid[2]!
    console.log(`${ratio <= MOST ? 'ok' : 'FAIL'} a room beside a row as large: ${ratio.toFixed(2)} times, at most ${MOST}`)
    await chat.close()
    await page.close()
  } finally {
    server.kill('SIGTERM')
    await done
    rmSync(dir, { recursive: true })
  }
}
