// fero.spawn (`spawn.1`; spec/SHELL.md 2.12, "As built at H9", pick 4): `node <file> ...` as a
// child process, the reader's other terminal from code. Copied from v4's (`api/spawn.ts`, with
// its signal file folded in), changed only where v5's walls and timings ask:
//   - the child process comes from client/src/node.ts, the one file that names it, and the timer
//     from client/src/world.ts (the clock lint); both are refused under a world;
//   - one SIGINT and one SIGTERM listener, kept here: put in place by the first live child and
//     taken away by the last, so a process with no child keeps Node's default;
//   - a stop waits GRACE, 15 s, not v4's 5 s: a server started again after a SIGKILL holds its
//     JavaScript thread for up to a whole lease (about 10.5 s, SHELL 7.2), and reads a Ctrl-C
//     sent meanwhile only after it.
//
// The handle is what a script or a check needs: the pid, what the process printed, and a stop()
// that is the reader's Ctrl-C (SIGINT, after which a fero process stops cleanly and exits 0) but
// gives up after GRACE ms (SIGKILL, null), so a broken clean stop fails the caller instead of
// hanging it. A child is tracked like a live thing: the parent's own Ctrl-C stops it and waits.
// A parent that dies on an error (a thrown assertion) takes its children with it on 'exit'
// (SIGKILL: the loop is gone, nothing is left to wait with); a parent killed by SIGKILL runs
// nothing and orphans them. The file resolves as the terminal would (against the working
// folder); stdout and stderr are echoed prefixed `[name pid]` so two copies of one file tell
// apart. stdin is closed unless asked for: `{ stdin: 'pipe' }` keeps it open and `write(line)`
// types a line into it (the reader's keystrokes and Enter), so a check can drive a role's
// readline the way the README's terminal does.
import path from 'node:path'
import { child as start, type Child } from '../client/src/node.ts'
import { later } from '../client/src/world.ts'

/** What `fero.spawn` takes: whether the child's standard input is kept open for `write`. */
export interface SpawnOpts { stdin?: 'pipe' | 'ignore' }

/** A child process `fero.spawn` started. */
export interface Spawned {
  /** The child's process id. */
  readonly pid: number
  /** Everything the child has printed on its standard output so far. */
  out: string
  /** Its exit code once it has ended and its output is read whole; null when a signal ended it. */
  readonly exited: Promise<number | null>
  /** Ctrl-C (SIGINT), then SIGKILL after GRACE ms: its exit code, or null when it was killed. */
  stop(): Promise<number | null>
  /** Types `line` and Enter into its standard input (spawned with `{ stdin: 'pipe' }`). */
  write(line: string): void
  /** Node's child process itself. */
  readonly child: Child
}

/** How long a stop waits for the child's own clean stop before SIGKILL, in ms. */
export const GRACE = 15_000

const children = new Set<Child>()
let hooked = false

/** The live children's stops; the signal listeners are in place while any is live. */
const live = new Set<() => Promise<unknown>>()
const SIGNALS = ['SIGINT', 'SIGTERM'] as const
let listening = false
const onSignal = (sig: NodeJS.Signals): void => {
  const others = process.listenerCount(sig) - 1
  void Promise.allSettled([...live].map((f) => f())).then(() => { if (others === 0) process.exit(0) })
}
const track = (f: () => Promise<unknown>): void => {
  live.add(f)
  if (!listening) { listening = true; for (const s of SIGNALS) process.on(s, onSignal) }
}
const untrack = (f: () => Promise<unknown>): void => {
  if (!live.delete(f) || live.size > 0) return
  listening = false
  for (const s of SIGNALS) process.off(s, onSignal)
}

/** Runs `file` with `args` as a child process of this Node.js (`spawn.1`). */
export const spawn = (file: string, args: string[] = [], opts: SpawnOpts = {}): Spawned => {
  if (!hooked) {
    hooked = true
    process.on('exit', () => { for (const c of children) if (c.exitCode === null && c.signalCode === null) c.kill('SIGKILL') })
  }
  const child = start(file, args, opts.stdin ?? 'ignore')
  children.add(child)
  const tag = `[${path.basename(file, path.extname(file))} ${child.pid ?? '?'}]`
  // A late write (the child ended between a check's look and its write) comes as EPIPE on the
  // pipe: said, not thrown at random.
  child.stdin?.on('error', (e) => { console.error(`${tag} stdin ${e.message}`) })
  // 'close', not 'exit': the pipes have drained, so `out` is whole once `exited` resolves.
  const exited = new Promise<number | null>((resolve) => {
    child.once('close', (code) => { resolve(code) })
    child.once('error', (e) => { console.error(`${tag} ${e.message}`); resolve(null) })
  })
  const handle: Spawned = {
    pid: child.pid ?? 0,
    out: '',
    exited,
    child,
    stop: async () => {
      child.kill('SIGINT')
      let stopTimer = (): void => {}
      const hung = new Promise<'hung'>((resolve) => { stopTimer = later(GRACE, () => { resolve('hung') }) })
      const code = await Promise.race([exited, hung])
      stopTimer()
      if (code !== 'hung') return code
      child.kill('SIGKILL')
      return exited
    },
    write: (line) => {
      if (!child.stdin) throw new Error(`fero.spawn: ${tag} has no stdin — spawn it with { stdin: 'pipe' } to type into it`)
      if (child.stdin.destroyed) throw new Error(`fero.spawn: ${tag} has exited — nothing reads its stdin`)
      child.stdin.write(`${line}\n`)
    },
  }
  const entry = handle.stop
  track(entry)
  void exited.then(() => { children.delete(child); untrack(entry) })
  for (const [stream, print] of [[child.stdout, console.log], [child.stderr, console.error]] as const) {
    if (!stream) continue // a spawn that failed before its pipes existed (EMFILE): 'error' tells the story
    let buf = ''
    stream.setEncoding('utf8')
      .on('data', (d: string) => {
        if (print === console.log) handle.out += d
        const lines = (buf + d).split('\n')
        buf = lines.pop() ?? ''
        for (const l of lines) print(`${tag} ${l}`)
      })
      .on('end', () => { if (buf) print(`${tag} ${buf}`) })
  }
  return handle
}
