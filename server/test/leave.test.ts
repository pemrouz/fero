// A client's process ends, and its session with it (client DESIGN 2.7, "A clean end"; spec/SHELL.md
// 2.12): a row it tied to its session goes at once, on a real server, whichever way the process
// ends but by a hard kill, after which the row waits for the session's lease to lapse.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fero } from '../index.ts'
import { endAll, ownDir, port, until } from './real.ts'

const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-leave-'))
after(() => { endAll(); fs.rmSync(scratch, { recursive: true, force: true }) })

/** It ties a row of its own name, says so, and once it reads a line ends the way that name says. */
const VISITOR = path.join(scratch, 'visitor.ts')
fs.writeFileSync(VISITOR, `import { fero } from ${JSON.stringify(path.join(import.meta.dirname, '..', 'index.ts'))}
const [host, way] = process.argv.slice(2)
if (way === 'listens') process.on('SIGINT', () => { process.exit(3) })
const here = await fero('here', { hosts: host, project: 'leave-test' })
await here.set([way], 1, { while: 'session' })
console.log('in')
await new Promise((ok) => process.stdin.once('data', ok))
process.stdin.destroy()
if (way === 'exit') process.exit(4)
if (way === 'throw') setTimeout(() => { throw new Error('nothing catches this') })
if (way === 'close') { await here.close(); setTimeout(() => {}, 60_000) }
`)

/** Each way, the signal it is sent if any, and how Node.js then says it ended: its code and its signal. */
const WAYS: readonly (readonly [way: string, signal: NodeJS.Signals | null, code: number | null, by: NodeJS.Signals | null])[] = [
  ['close', null, null, null],
  ['runs out', null, 0, null],
  ['exit', null, 4, null],
  ['throw', null, 1, null],
  ['SIGINT', 'SIGINT', null, 'SIGINT'],
  ['SIGTERM', 'SIGTERM', null, 'SIGTERM'],
  ['listens', 'SIGINT', 3, null],
  ['SIGKILL', 'SIGKILL', null, 'SIGKILL'],
]

test('a row tied to a client\'s session goes at once as its process ends, but by a hard kill', { timeout: 60_000 }, async () => {
  const host = `127.0.0.1:${await port()}`
  await fero('here', { server: true, project: 'leave-test', hosts: [host], me: 0, dir: ownDir(scratch) })
  let rows: string[] = []
  const watch = await fero('here', { hosts: host, project: 'leave-test' }) as { data: { connect: (fn: (now: object) => void) => void } }
  watch.data.connect((now) => { rows = Object.keys(now) })
  const kids = WAYS.map(([way]) => {
    const kid = spawn(process.execPath, ['--no-warnings', VISITOR, host, way], { stdio: ['pipe', 'pipe', 'ignore'] })
    const said = new Promise((ok) => kid.stdout.once('data', ok))
    const ended = new Promise<unknown[]>((ok) => kid.once('exit', (code, signal) => { ok([code, signal]) }))
    return { kid, said, ended }
  })
  try {
    await Promise.all(kids.map((k) => k.said))
    await until('every row', () => rows.length === WAYS.length)
    for (const [i, [, signal]] of WAYS.entries()) {
      if (signal === null) kids[i]!.kid.stdin!.write('go\n')
      else kids[i]!.kid.kill(signal)
    }
    await until('all but the killed one gone', () => rows.length === 1, 4_000)
    assert.deepEqual(rows, ['SIGKILL'])
    for (const [i, [way, , code, by]] of WAYS.entries()) if (way !== 'close') assert.deepEqual(await kids[i]!.ended, [code, by], way)
  } finally {
    for (const { kid } of kids) kid.kill('SIGKILL')
  }
})
