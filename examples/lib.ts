// What every example's check shares: it starts the example's files as you would in terminals,
// waits for what they print, and ends with `ok`. Only a check.ts imports it. The files an
// example teaches stand on their own.
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { isDeepStrictEqual } from 'node:util'
import { fero, type Spawned } from '../server/index.ts'

export const sleep = (ms: number): Promise<void> => new Promise((ok) => { setTimeout(ok, ms) })

class Failed extends Error {}

/** Waits until `f` gives something other than undefined or false, and gives that. */
export const until = async <T>(what: string, f: () => T | undefined | false, seconds = 15): Promise<T> => {
  const end = performance.now() + seconds * 1000
  for (;;) {
    const v = f()
    if (v !== undefined && v !== false) return v
    if (performance.now() > end) throw new Failed(`${what}: not within ${seconds} s`)
    await sleep(10)
  }
}

/** Fails the check unless `got` equals `want`, field by field. */
export const same = (what: string, got: unknown, want: unknown): void => {
  if (!isDeepStrictEqual(got, want)) throw new Failed(`${what} is ${JSON.stringify(got)}, not ${JSON.stringify(want)}`)
}

/** One file of the example, running as its own process. */
export class Terminal {
  readonly name: string
  readonly #child: Spawned
  #from = 0
  #crashed = false

  constructor(name: string, child: Spawned) {
    this.name = name
    this.#child = child
  }

  /** The whole lines it has printed so far. */
  get lines(): string[] { return this.#child.out.split('\n').slice(0, -1) }

  /** Waits for its next line that `want` matches (a string: the whole line), and gives that line. */
  sees(want: string | RegExp, seconds?: number): Promise<string> {
    return until(`${this.name} prints ${String(want)}`, () => {
      const all = this.lines
      const at = all.findIndex((l, i) => i >= this.#from && (typeof want === 'string' ? l === want : want.test(l)))
      if (at < 0) return undefined
      this.#from = at + 1
      return all[at]
    }, seconds)
  }

  /** Types a line and Enter. */
  type(line: string): void { this.#child.write(line) }

  /** Waits for it to end by itself, and gives its lines. */
  async ends(seconds = 30): Promise<string[]> {
    let code: number | null | undefined
    void this.#child.exited.then((c) => { code = c })
    await until(`${this.name} ends`, () => code !== undefined, seconds)
    if (code !== 0) throw new Failed(`${this.name} ended with ${String(code)}, not 0`)
    return this.lines
  }

  /** Ctrl-C: it must stop by it, cleanly where it has a clean stop of its own. */
  async stop(): Promise<void> {
    if (this.#crashed) return
    const code = await this.#child.stop()
    if (code !== 0 && this.#child.child.signalCode !== 'SIGINT') throw new Failed(`${this.name} did not stop cleanly on Ctrl-C (exit code ${String(code)})`)
  }

  /** Dies at once, as in a crash: no clean stop, nothing said. */
  async crash(): Promise<void> {
    this.#crashed = true
    this.#child.child.kill('SIGKILL')
    await this.#child.exited
  }
}

/** What a check is given. */
export interface Stage {
  /** Starts `server.ts`, or its server `n`, on a folder of the check's own; again, on the same one. */
  server(n?: number): Terminal
  /** Starts `<file>.ts` of the example, as `node <file>.ts <args>` in a terminal of its own. */
  start(file: string, ...args: string[]): Terminal
  /** Starts it, waits for it to end by itself, and gives its lines. */
  run(file: string, ...args: string[]): Promise<string[]>
  /** The lines the example's README shows for `title`: the code block that opens ```text title. */
  readme(title: string): string[]
}

/** Runs one example's check: prints `ok`, or `FAIL <example>: <why>` and exits with 1. */
export const check = async (meta: ImportMeta, run: (t: Stage) => Promise<void>): Promise<void> => {
  const example = path.basename(meta.dirname)
  // The files beside this check, by its own ending: .ts here, .js in the packed install.
  const ext = path.extname(meta.filename)
  const data = fs.mkdtempSync(path.join(os.tmpdir(), `fero-${example}-`))
  const open: Terminal[] = []
  const start = (file: string, ...args: string[]): Terminal => {
    const t = new Terminal([file, ...args.filter((a) => !a.startsWith('--'))].join(' '), fero.spawn(path.join(meta.dirname, file + ext), args, { stdin: 'pipe' }))
    open.push(t)
    return t
  }
  try {
    await run({
      server: (n) => {
        const dir = path.join(data, String(n ?? 1))
        fs.mkdirSync(dir, { recursive: true })
        return start('server', ...(n === undefined ? [] : [String(n)]), `--fero.dir=${dir}`)
      },
      start,
      run: (file, ...args) => start(file, ...args).ends(),
      readme: (title) => {
        const text = fs.readFileSync(path.join(meta.dirname, 'README.md'), 'utf8')
        const block = text.split('```text ' + title + '\n')[1]?.split('\n```')[0]
        if (block === undefined) throw new Failed(`its README has no block for ${title}`)
        return block.split('\n')
      },
    })
    for (const t of open.reverse()) await t.stop()
    fs.rmSync(data, { recursive: true, force: true })
    console.log('ok')
  } catch (e) {
    await Promise.allSettled(open.map((t) => t.stop()))
    console.log(`the servers' data is kept in ${data}`)
    console.log(`FAIL ${example}: ${e instanceof Failed ? e.message : String((e as Error)?.stack ?? e)}`)
    // A link the check opened itself would keep it from ending.
    process.exit(1)
  }
}
