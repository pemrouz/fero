// Where a run lives (cli/DESIGN.md 2.2): the project's name and folder, the run's own folder with
// its addresses, and the ports, picked once and kept.
import fs from 'node:fs'
import net from 'node:net'
import path from 'node:path'
import { type CommandConfig, commandConfig } from '../server/config.ts'
import { FeroError } from '../client/src/error.ts'
import { Asked } from './ask.ts'

/** The config a command reads; a refusal of it is thrown. */
export const settings = (): CommandConfig => {
  const c = commandConfig()
  if (c instanceof FeroError) throw c
  return c
}

/** A run's project: the config's, with `--as`'s name after an `@`. */
export const projectOf = (c: CommandConfig, as: string | undefined): string | null => {
  if (as !== undefined && !/^[\w.-]+$/.test(as)) throw new Asked(`--as ${as} is no name for a run`, 'Use letters, digits, dots and dashes.')
  return c.project === undefined ? null : as === undefined ? c.project : `${c.project}@${as}`
}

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

/** A run's folder and its servers' addresses, in order. */
export interface Run { readonly folder: string, readonly hosts: readonly string[] }

/** The folder of `project`'s run in the project at `folder`, made the first time with `copies` addresses. */
export const runOf = async (folder: string, project: string, copies: number | undefined): Promise<Run> => {
  const own = path.join(folder, '.fero', project)
  const file = path.join(own, 'run.json')
  if (fs.existsSync(file)) {
    const { hosts } = JSON.parse(fs.readFileSync(file, 'utf8')) as { hosts: string[] }
    if (copies !== undefined && copies !== hosts.length) {
      throw new Asked(`${project} was started with ${servers(hosts.length)}, and their number can't change yet`, `Leave --copies out, or start another run with --as <name> --copies ${copies}.`)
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
  // It holds every row, so it is its owner's alone to read, and never the project's to commit.
  const top = path.join(folder, '.fero')
  fs.mkdirSync(top, { recursive: true, mode: 0o700 })
  fs.writeFileSync(path.join(top, '.gitignore'), '*\n')
  fs.mkdirSync(own, { recursive: true })
  const hosts = await pick(copies ?? 1)
  fs.writeFileSync(file, `${JSON.stringify({ project, hosts }, null, 2)}\n`)
  return { folder: own, hosts }
}

/** `1 server`, `3 servers`. */
export const servers = (n: number): string => `${n} server${n === 1 ? '' : 's'}`
