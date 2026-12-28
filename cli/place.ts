// Where a run lives (cli/DESIGN.md 2.2): the project's folder, the run's own folder with its
// addresses, and the ports, picked once and kept.
import fs from 'node:fs'
import net from 'node:net'
import path from 'node:path'
import { type CommandConfig, KEEPS, RUN_NAME, commandConfig, jsonOf } from '../server/config.ts'
import { FeroError } from '../client/src/error.ts'
import { Asked } from './ask.ts'

/** The folder a project is. */
export type Home = NonNullable<CommandConfig['home']>

/** The config a command reads; a refusal of it is thrown. */
export const settings = (): CommandConfig => {
  const c = commandConfig()
  if (c instanceof FeroError) throw c
  return c
}

/** The project's folder, or what to do when there is none. */
export const homeOf = (c: CommandConfig): Home => {
  if (c.home === null) throw new Asked('there is no package.json here or above', 'Go to your project\'s folder first, or start one with fero init.')
  return c.home
}

/** The run a command names, by `--as` or as the config has it; undefined for none. */
export const runNamed = (c: CommandConfig, as: string | undefined): string | undefined => {
  if (as !== undefined && !RUN_NAME.test(as)) throw new Asked(`--as ${as} is no name for a run`, 'Use letters, digits, dots and dashes.')
  return as ?? c.run
}

/** A project's name for a person: without the characters that tell its folder from others. */
export const short = (project: string): string => project.replace(/-[0-9a-f]{8}(?=@|$)/, '')

const LOW = 21_000
const HIGH = 32_000
const LOCAL = '127.0.0.1'
/** How long a run waits for its own ports to be free, in ms. */
const LET_GO_MS = 2000

/** Whether nothing listens on `port` of this computer. */
const free = (port: number): Promise<boolean> => new Promise((resolve) => {
  const s = net.createServer()
  s.once('error', () => { resolve(false) })
  s.listen(port, LOCAL, () => { s.close(() => { resolve(true) }) })
})

/**
 * `n` free addresses. Below the ports the system hands out by itself, so that none is another
 * program's by chance when the run starts again.
 */
const pick = async (n: number): Promise<string[]> => {
  const out: string[] = []
  for (let port = LOW + Math.floor(Math.random() * (HIGH - LOW - 1000)); out.length < n; port++) {
    if (port >= HIGH) throw new Error('no free port between 21000 and 31999')
    if (await free(port)) out.push(`${LOCAL}:${port}`)
  }
  return out
}

/** A run's own folder, in the project's. */
export const folderOf = (home: string, run: string): string => path.join(home, '.fero', run)

/**
 * `.fero/`, which holds every row: its owner's alone to read, never the project's to commit, and
 * kept with the project its rows are of, so that a folder that moves takes them along.
 */
export const keepRows = (home: Home): void => {
  const file = path.join(home.folder, KEEPS)
  const { project, folder } = jsonOf(fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : null)
  if (typeof project === 'string' && project !== home.project) throw new Asked(`the rows in ${path.dirname(file)} were copied from ${String(folder)}, which has them still`, 'Run them there, or delete the .fero folder here to start with none.')
  if (folder === home.folder) return
  fs.mkdirSync(path.dirname(file), { recursive: true, mode: 0o700 })
  fs.writeFileSync(path.join(path.dirname(file), '.gitignore'), '*\n')
  fs.writeFileSync(file, `${JSON.stringify({ project: home.project, folder: home.folder }, null, 2)}\n`)
}

/** A run's folder and its servers' addresses, in order. */
export interface Run { readonly folder: string, readonly hosts: readonly string[] }

/** `run` of the project in `home`, its folder made the first time with `copies` addresses. */
export const runOf = async (home: Home, run: string, copies: number | undefined): Promise<Run> => {
  const own = folderOf(home.folder, run)
  const file = path.join(own, 'run.json')
  if (fs.existsSync(file)) {
    const { hosts } = JSON.parse(fs.readFileSync(file, 'utf8')) as { hosts: string[] }
    if (copies !== undefined && copies !== hosts.length) {
      throw new Asked(`this run was started with ${servers(hosts.length)}, and their number can't change yet`, `Leave --copies out, or start another run with --as <name> --copies ${copies}.`)
    }
    // The servers of a run that was just killed let go of theirs in a moment.
    const end = Date.now() + LET_GO_MS
    for (const h of hosts) {
      while (!await free(Number(h.slice(h.lastIndexOf(':') + 1)))) {
        if (Date.now() > end) throw new Error(`another program listens on ${h}, which is this run's`)
        await new Promise((resolve) => { setTimeout(resolve, 50) })
      }
    }
    return { folder: own, hosts }
  }
  fs.mkdirSync(own, { recursive: true })
  const hosts = await pick(copies ?? 1)
  fs.writeFileSync(file, `${JSON.stringify({ hosts }, null, 2)}\n`)
  return { folder: own, hosts }
}

/** `1 server`, `3 servers`. */
export const servers = (n: number): string => `${n} server${n === 1 ? '' : 's'}`
