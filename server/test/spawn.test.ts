// fero.spawn (`spawn.1`; spec/SHELL.md 2.12, "As built at H9", pick 4) over real processes: the
// reader's other terminal, from code. Copied from v4's api/spawn.test.ts with its four rows; the
// first runs a plain child with its own clean stop, since v5 has no v4 cluster member, and the
// fifth is v5's: a stop sent while a child's JavaScript thread is held as long as a restart's
// lease wait. Every child here is a whole script written to a scratch folder: what a reader's
// `node server.ts` or `node check.ts` is.
import { test, after } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fero, type Spawned } from '../index.ts'
import { GRACE } from '../spawn.ts'

const INDEX = JSON.stringify(path.join(import.meta.dirname, '..', 'index.ts'))
const dirs: string[] = []
after(() => { for (const d of dirs) fs.rmSync(d, { recursive: true, force: true }) })
const script = (name: string, src: string): string => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-spawn-'))
  dirs.push(dir)
  fs.writeFileSync(path.join(dir, name), src)
  return path.join(dir, name)
}

/** Waits until `f()` holds: true, or false after `ms`. */
const until = async (f: () => boolean, ms: number): Promise<boolean> => {
  const end = Date.now() + ms
  while (!f()) {
    if (Date.now() > end) return false
    await new Promise((ok) => { setTimeout(ok, 10) })
  }
  return true
}
/** No such process, or a zombie nobody has reaped yet (an orphan's reaper is whoever inherits it). */
const gone = (pid: number): Promise<boolean> => until(() => {
  try { process.kill(pid, 0) } catch { return true }
  try { return /State:\s+Z/.test(fs.readFileSync(`/proc/${pid}/status`, 'utf8')) } catch { return false }
}, 5000)
const kill = (...pids: (number | Spawned)[]): void => {
  for (const p of pids) { try { process.kill(typeof p === 'number' ? p : p.pid, 'SIGKILL') } catch { /* gone */ } }
}

const LIMIT = { timeout: 60_000 }

test('fero.spawn runs `node <file>`: out is what it printed, stop() is the reader\'s Ctrl-C, and a second SIGINT 20 ms in (the terminal\'s group delivery) does not cut the clean stop short', LIMIT, async () => {
  const member = script('member.ts', `let stopping = false
process.on('SIGINT', () => {
  if (stopping) return
  stopping = true
  setTimeout(() => { console.log('stopped cleanly'); process.exit(0) }, 200)
})
console.log('up', process.pid)
setInterval(() => {}, 1000)
`)
  const child = fero.spawn(member)
  try {
    assert.ok(await until(() => child.out.includes(`up ${child.pid}`), 10_000), 'stdout is captured on the handle, and pid is the child\'s')
    const stopped = child.stop()
    setTimeout(() => { try { process.kill(child.pid, 'SIGINT') } catch { /* gone */ } }, 20) // the tty's copy of the same Ctrl-C
    assert.equal(await stopped, 0, 'stop() resolved the clean exit code: the second signal joined the stop')
    assert.ok(child.out.includes('stopped cleanly'), `the child's own stop ran to its end (${JSON.stringify(child.out)})`)
    assert.equal(await child.stop(), 0, 'a second stop() answers the same')
  } finally {
    kill(child)
  }
})

test('stop() gives up: a child that ignores SIGINT is SIGKILLed after the grace and stop() resolves null; the signal listener leaves with the last child', LIMIT, async () => {
  const stuck = script('stuck.ts', "process.on('SIGINT', () => {})\nconsole.log('stuck')\nsetInterval(() => {}, 1000)\n")
  const listeners = process.listenerCount('SIGINT')
  const child = fero.spawn(stuck)
  try {
    assert.equal(process.listenerCount('SIGINT'), listeners + 1, 'a spawned child installs the one listener')
    assert.ok(await until(() => child.out.includes('stuck'), 10_000), 'the child is up')
    const t0 = Date.now()
    assert.equal(await child.stop(), null, 'null: the grace ran out')
    const ms = Date.now() - t0
    assert.ok(ms >= GRACE - 100 && ms < GRACE + 4000, `the grace of ${GRACE} ms (${ms} ms)`)
    assert.equal(child.child.signalCode, 'SIGKILL', 'ended by SIGKILL')
    assert.equal(process.listenerCount('SIGINT'), listeners, 'the listener is gone with the last child')
  } finally {
    kill(child)
  }
})

test('a parent\'s Ctrl-C stops the children it spawned, waits for their own stop, and exits 0; a parent that dies on a thrown error takes them with it; the echo names the file and the pid, and out is stdout only', LIMIT, async () => {
  // The SIGINT handler goes in before 'hello': 'hello' tells the test the child is ready for its
  // Ctrl-C. Printed first, a busy box could stall the child between the two lines, and the Ctrl-C
  // would meet Node's default (death by SIGINT, no 'bye').
  const idle = script('idle.ts', `process.on('SIGINT', () => setTimeout(() => { console.log('bye'); process.exit(0) }, 300))
console.log('hello')
console.error('oops')
setInterval(() => {}, 1000)
`)
  const parent = script('parent.ts', `import { fero } from ${INDEX}
const c = fero.spawn(${JSON.stringify(idle)})
console.log('child', c.pid)
await new Promise((r) => setTimeout(r, 300))
if (process.argv[2] === 'throw') throw new Error('boom')
setInterval(() => {}, 1000)
`)
  const childOf = (p: Spawned): number => Number(/child (\d+)/.exec(p.out)?.[1] ?? -1)
  const p1 = fero.spawn(parent)
  const p2 = fero.spawn(parent, ['throw'])
  try {
    // A Ctrl-C to the parent alone (not the terminal's group): it stops its child, waits, and exits 0.
    assert.ok(await until(() => childOf(p1) > 0 && p1.out.includes('] hello'), 20_000), 'the parent echoed the child')
    assert.ok(p1.out.includes(`[idle ${childOf(p1)}] hello`), `the echo is prefixed with the file and the pid (${p1.out})`)
    assert.ok(!p1.out.includes('oops'), 'stderr is echoed to stderr and never lands in out')
    assert.equal(await p1.stop(), 0, 'the parent exited 0 on SIGINT: nothing of its own listens, so fero exits for it')
    assert.ok(p1.out.includes(`[idle ${childOf(p1)}] bye`), `the parent waited for its child's own stop before exiting (${JSON.stringify(p1.out)})`)
    assert.ok(await gone(childOf(p1)), 'the grandchild is gone: the parent stopped it before exiting')
    // A thrown error: the parent dies with code 1 and its exit hook SIGKILLs the child.
    assert.equal(await p2.exited, 1, 'the parent died on the throw')
    assert.ok(childOf(p2) > 0, 'its output is whole once exited resolves')
    assert.ok(await gone(childOf(p2)), 'the grandchild is gone: a dying parent takes its children')
  } finally {
    kill(p1, p2, childOf(p1), childOf(p2))
  }
})

test('fero.spawn(file, args, { stdin: \'pipe\' }) keeps the child\'s stdin open and write(line) types a line and Enter into it; by default stdin is closed, so write() throws with the pointer, and a write after the child exited throws too', LIMIT, async () => {
  const echo = script('echo.ts', `import readline from 'node:readline'
for await (const line of readline.createInterface({ input: process.stdin })) console.log('heard', line)
console.log('stdin closed')
`)
  const typed = fero.spawn(echo, [], { stdin: 'pipe' })
  const closed = fero.spawn(echo)
  try {
    // The default: no stdin at all, and the pointer names the option.
    assert.equal(closed.child.stdin, null, 'the default spawn has no stdin')
    assert.throws(() => { closed.write('hi') }, /has no stdin — spawn it with \{ stdin: 'pipe' \}/, 'write() on it throws with the pointer')
    assert.equal(await closed.exited, 0, 'its readline ended at once: stdin was closed')
    assert.ok(closed.out.includes('stdin closed') && !closed.out.includes('heard'), `it heard nothing (${JSON.stringify(closed.out)})`)
    // The piped child: each write is one line of the reader's typing.
    typed.write('hello there')
    assert.ok(await until(() => typed.out.includes('heard hello there'), 10_000), `the child heard the line (${JSON.stringify(typed.out)})`)
    typed.write('and this')
    assert.ok(await until(() => typed.out.includes('heard and this'), 10_000), 'and the next one: stdin stays open between lines')
    assert.ok(!typed.out.includes('stdin closed'), 'its readline is still listening')
    typed.child.stdin?.end()
    assert.equal(await typed.exited, 0, 'closing stdin ends the readline and the child exits by itself')
    assert.ok(typed.out.endsWith('stdin closed\n'), `out is whole (${JSON.stringify(typed.out)})`)
    assert.throws(() => { typed.write('late') }, /has exited — nothing reads its stdin/, 'a write to an exited child throws instead of dying on EPIPE')
  } finally {
    kill(typed, closed)
  }
})

test('a Ctrl-C sent while the child\'s JavaScript thread is held as long as a restart\'s lease wait (about 10.5 s) is read after it, and the clean stop still ends with exit code 0', LIMIT, async () => {
  // The child takes its Ctrl-C handler, says so, then holds its thread 10.5 s, as a server's
  // start on a dir after a SIGKILL does (SHELL 7.2). With v4's 5 s grace this stop was a SIGKILL.
  const held = script('held.ts', `process.on('SIGINT', () => { console.log('stopped cleanly'); process.exit(0) })
console.log('holding')
Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 10_500)
console.log('free')
setInterval(() => {}, 1000)
`)
  const child = fero.spawn(held)
  try {
    assert.ok(await until(() => child.out.includes('holding'), 10_000), 'the child holds its thread')
    const t0 = Date.now()
    assert.equal(await child.stop(), 0, `the clean stop's exit code, not a SIGKILL (${JSON.stringify(child.out)})`)
    assert.ok(Date.now() - t0 >= 9_000, 'the stop waited out the hold')
    assert.ok(child.out.includes('stopped cleanly'), 'the child\'s own stop ran')
  } finally {
    kill(child)
  }
})

test('out is whole when exited resolves: a child that prints and exits at once, while this process is busy, has every byte there (the child\'s close, not its exit)', LIMIT, async () => {
  // The child's bytes sit in the pipe, unread, when it ends: this process is held 400 ms right
  // after the spawns, so its exit and its output are both waiting when its loop runs again.
  const loud = script('loud.ts', `process.stdout.write('x'.repeat(60_000) + '\\n')\nprocess.stdout.write('end\\n')\n`)
  for (let round = 0; round < 5; round++) {
    const children = [fero.spawn(loud), fero.spawn(loud), fero.spawn(loud)]
    try {
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 400)
      for (const c of children) {
        assert.equal(await c.exited, 0, 'the child ended by itself')
        assert.equal(c.out.length, 60_000 + 1 + 4, `out holds every byte it printed (round ${round})`)
      }
    } finally {
      kill(...children)
    }
  }
})

test('a parent with a SIGINT listener of its own is not exited by fero.spawn\'s: its child is stopped, the parent goes on', LIMIT, async () => {
  const idle = script('idle2.ts', `process.on('SIGINT', () => setTimeout(() => { console.log('bye'); process.exit(0) }, 100))
console.log('hello')
setInterval(() => {}, 1000)
`)
  const parent = script('mine.ts', `import { fero } from ${INDEX}
process.on('SIGINT', () => console.log('mine'))
const c = fero.spawn(${JSON.stringify(idle)})
console.log('child', c.pid)
setInterval(() => {}, 1000)
`)
  const p = fero.spawn(parent)
  const childOf = (): number => Number(/child (\d+)/.exec(p.out)?.[1] ?? -1)
  try {
    assert.ok(await until(() => childOf() > 0 && p.out.includes('] hello'), 20_000), 'the parent echoed its child')
    process.kill(p.pid, 'SIGINT')
    assert.ok(await until(() => p.out.includes(`[idle2 ${childOf()}] bye`) && p.out.includes('mine'), 10_000), `the child stopped, and the parent's own listener ran (${JSON.stringify(p.out)})`)
    assert.ok(await gone(childOf()), 'the child is gone')
    await new Promise((ok) => { setTimeout(ok, 1500) })
    assert.equal(p.child.exitCode, null, 'the parent is still running: it did not exit for a listener of its own')
    assert.equal(p.child.signalCode, null)
  } finally {
    kill(p, childOf())
  }
})

