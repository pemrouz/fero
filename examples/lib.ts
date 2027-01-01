// What every example's check shares: it starts the example's files as you would in terminals,
// waits for what they print, and ends with `ok`. Only a check.ts imports it. The files an
// example teaches stand on their own.
import { execFile } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import { isDeepStrictEqual } from 'node:util'
import { fero, type Spawned } from '../server/index.ts'

/** The command `fero`. The packed test points this one path at the installed package. */
const FERO = path.join(import.meta.dirname, '../cli/index.ts')
/** The run a check's servers and clients are of, beside one of your own. */
const RUN = 'check'

export const sleep = (ms: number): Promise<void> => new Promise((ok) => { setTimeout(ok, ms) })

class Failed extends Error {}

/** Waits until `f` gives something other than undefined or false, and gives that. */
export const until = async <T>(what: string, f: () => T | undefined | false | Promise<T | undefined | false>, seconds = 15): Promise<T> => {
  const end = performance.now() + seconds * 1000
  for (;;) {
    const v = await f()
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

  /** Ctrl-Z: it stands still where it is, until `goesOn()`. */
  freezes(): void { this.#child.child.kill('SIGSTOP') }

  /** `fg`: it goes on. */
  goesOn(): void { this.#child.child.kill('SIGCONT') }

  /** Dies at once, as in a crash: no clean stop, nothing said. */
  async crash(): Promise<void> {
    this.#crashed = true
    this.#child.child.kill('SIGKILL')
    await this.#child.exited
  }
}

/** One server, as `fero ls <resource>` shows it. */
export interface Server { readonly server: number, readonly pid: number, readonly state: string, readonly leads: readonly number[], readonly behind: number | null }

/** The example's servers, kept by `fero run`: it starts one that died again after a second. */
export class Servers extends Terminal {
  /** What `fero ls <resource>` says of each. */
  async ls(resource: string): Promise<readonly Server[]> {
    const said = await new Promise<string>((ok) => { execFile(process.execPath, [FERO, 'ls', resource, '--json', '--as', RUN], (_, out) => { ok(out) }) })
    return said === '' ? [] : (JSON.parse(said) as { servers: Server[] }).servers
  }

  /** The server that leads a group, such as `sales/0`. */
  leader(group: string): Promise<Server> {
    const [resource = '', number] = group.split('/')
    return until(`a leader of ${group}`, async () => (await this.ls(resource)).find((s) => s.leads.includes(Number(number))))
  }

  /** `kill -9`: it dies at once, as in a crash. */
  async kill(s: Server): Promise<void> {
    process.kill(s.pid, 'SIGKILL')
    await this.sees(new RegExp(`^${s.server} +ended`))
  }

  /** Waits until a server that died is up again, and has every write of a resource. */
  async back(s: Server, resource: string): Promise<void> {
    await this.sees(new RegExp(`^${s.server} +up again`), 30)
    await until(`server ${s.server} has all of ${resource}`, async () => (await this.ls(resource)).some((now) => now.server === s.server && now.behind === 0), 30)
  }
}

/** What a check has to work with. */
export interface Stage {
  /** Starts `n` of the example's server, `fero run --servers 3`, and waits until all are up. */
  servers(n: number): Promise<Servers>
  /** Starts `<file>.ts` of the example, as `node <file>.ts <args>` in a terminal of its own. A client waits for its server. */
  start(file: string, ...args: string[]): Terminal
  /** Starts it, waits for it to end by itself, and gives its lines. */
  run(file: string, ...args: string[]): Promise<string[]>
  /** The lines the example's README shows for `title`: the code block that opens ```text title. */
  readme(title: string): string[]
}

/** Runs one example's check: prints `ok`, or `FAIL <example>: <why>` and exits with 1. */
export const check = async (meta: ImportMeta, play: (t: Stage) => Promise<void>): Promise<void> => {
  const example = path.basename(meta.dirname)
  // The files beside this check, by its own ending: .ts here, .js in the packed install.
  const ext = path.extname(meta.filename)
  // Everything runs from the example's folder, as its README says, and joins the check's own run.
  process.chdir(meta.dirname)
  process.env['FERO_RUN'] = RUN
  const rows = path.join('.fero', RUN)
  fs.rmSync(rows, { recursive: true, force: true })
  const open: Terminal[] = []
  const opened = <T extends Terminal>(t: T): T => { open.push(t); return t }
  let code = 0
  const start = (file: string, ...args: string[]): Terminal => opened(new Terminal([file, ...args].join(' '), fero.spawn(file + ext, args, { stdin: 'pipe' })))
  try {
    await play({
      servers: async (n) => {
        const s = opened(new Servers('fero run', fero.spawn(FERO, ['run', `server${ext}`, '--servers', String(n), '--as', RUN])))
        await s.sees(/^ready/)
        return s
      },
      start,
      run: (file, ...args) => start(file, ...args).ends(),
      readme: (title) => {
        const text = fs.readFileSync('README.md', 'utf8')
        const block = text.split('```text ' + title + '\n')[1]?.split('\n```')[0]
        if (block === undefined) throw new Failed(`its README has no block for ${title}`)
        return block.split('\n')
      },
    })
    for (const t of open.reverse()) await t.stop()
    fs.rmSync(rows, { recursive: true, force: true })
    console.log('ok')
  } catch (e) {
    await Promise.allSettled(open.map((t) => t.stop()))
    console.log(`the servers' rows are kept in ${path.resolve(rows)}`)
    console.log(`FAIL ${example}: ${e instanceof Failed ? e.message : String((e as Error)?.stack ?? e)}`)
    code = 1
  }
  // A link the check opened itself would keep it from ending.
  process.exit(code)
}
