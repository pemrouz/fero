// What a process shares among the resources it opens (spec/SHELL.md 2.12): one server and one
// client at most. An open that needs one and finds none starts it here. Each ends by itself with
// the last resource opened on it: the shell sees to the server (shell.ts), live.ts to the client.
//
// A server with its place set (`hosts`, `me`, `dir`) starts at once, in the open's own call. One
// that takes its place in its project's folder (folder.ts) asks the system first, and every open
// made meanwhile waits for it.
import fs from 'node:fs'
import type { Client } from '../client/src/client.ts'
import { codeNumber } from '../client/src/codec/code.ts'
import { FeroError, refused } from '../client/src/error.ts'
import { theClient } from '../client/src/index.ts'
import { type Half, liveClient, startClient, stopClient } from '../client/src/live.ts'
import { half } from '../client/src/node.ts'
import { later } from '../client/src/world.ts'
import { type FolderSettings, type OpenConfig, RUN_VAR, type Runs, developing, joinRun, leaveRun, runOf } from './config.ts'
import { BESIDE, inFolder, upInstead } from './folder.ts'
import type { Settings } from './line.ts'
import type { Main } from './main.ts'
import type { ServerOpened } from './open.ts'
import type { Opened } from '../client/src/index.ts'
import { type Health, health, settingsNow, startShell } from './shell.ts'
import { onExit } from './signals.ts'

/** What an app's test world (spec/WORLD.md) gives this process's server and client to run on. */
export interface Stage {
  /** What its server starts with, whatever the open says. */
  readonly settings: Settings
  /** Its links. */
  readonly half: Half
  /** The names its servers opened, which a client may open (`world.1`). */
  readonly names: Set<string>
  /**
   * An open of a name the world begins with rows of, answered once they are there (`world.4`);
   * null when it owes the name none. `go` is the open once more.
   */
  readonly first: (name: string, opts: Readonly<Record<string, unknown>>, server: boolean, go: () => Promise<ServerOpened | Opened>) => Promise<ServerOpened | Opened> | null
}
let stage: Stage | null = null
/** The app's test world this process is in, or null. */
export const stageNow = (): Stage | null => stage
/** Puts the process in an app's test world, or takes it out: server/test-world alone calls it. */
export const setStage = (s: Stage | null): void => { stage = s }

/** What a client here runs on: a test world's links, or Node. */
export const halfNow = (): Half => stage?.half ?? half

let starting: Promise<Main> | null = null
/** A server's start under way, or null. */
export const startsNow = (): Promise<Main> | null => starting

/** What this process runs with now (`config-cascade.3`). `listen` is true: a live server always listens. */
export const runsNow = (): Runs => {
  const s = settingsNow()
  const c = liveClient()
  return { server: s === null ? null : { ...s, listen: true }, client: c === null ? null : { project: c.project, memory: c.memory } }
}

/** Starts the shell. What the addon refuses is a FeroError (`error-shape.1`): its error names the code and says why. */
const start = (s: Settings, name: string, ended?: () => void): Main => {
  try {
    return startShell(s, ended)
  } catch (e) {
    const { code } = e as { code?: unknown }
    if (!(e instanceof Error) || typeof code !== 'string' || codeNumber(code) < 0) throw e
    const hint = ended !== undefined && e.message.includes('it holds project') ? `Its rows are another project's: ${BESIDE}.`
      : fs.existsSync(s.dir) ? 'Check this server\'s settings.' : `There is no folder ${s.dir}. Make it if this server is new, or correct dir: fero never makes it, so a path typed wrong is not taken for an empty one.`
    throw refused(code, name, { detail: e.message.replace(/^fero: [\w-]+ \(\d+\): /, ''), ...(code === 'config' ? { hint } : {}) })
  }
}

/** Starts this process's server, or joins the start under way. A start that fails throws or rejects, and leaves nothing. */
export const startServer = (s: Settings | FolderSettings, name: string): Main | Promise<Main> => {
  if (starting !== null) return starting
  if (!('home' in s)) {
    const m = start(s, name)
    leaveRun(s.project)
    return m
  }
  starting = startInFolder(s, name).finally(() => { starting = null })
  return starting
}

const startInFolder = async (s: FolderSettings, name: string): Promise<Main> => {
  const at = await inFolder(s, name)
  try {
    const m = start(at.settings, name, at.end)
    // Its next server goes on with the same rows, and its client and children are of that run.
    joinRun(s.project, at.run)
    at.up((): Health | null => { try { return health() } catch { return null } })
    return m
  } catch (e) {
    at.end()
    throw e
  }
}

/** The client an open runs on: this process's, else one started for the project the open's config names. */
export const clientFor = (c: OpenConfig): Client => {
  const has = theClient()
  if (has !== null) return has
  const runs = stage?.settings ?? settingsNow()
  const project = runs?.project ?? c.project()
  if (project instanceof FeroError) throw project
  // One process, one bound: its server's, where it runs one.
  const memory = runs === null ? c.memory() : runs.memory ?? null
  if (memory instanceof FeroError) throw memory
  // Its session ends as the process does (client DESIGN 2.7).
  return startClient(halfNow(), project, developing(), onExit(stopClient, false), memory)
}

/** How long an open waits for a server before it looks for other runs, in ms. */
const ALONE_MS = 1000
let looked = false
/** Says, once a process, which other runs a client whose own is not up can join (cli/DESIGN.md 2.2); `opened` is its open. */
export const sayRuns = (opened: Promise<unknown>): void => {
  const answered = later(ALONE_MS, async () => {
    const project = liveClient()?.project
    if (looked || project === undefined) return
    looked = true
    const runs = await upInstead(project).catch(() => [])
    if (runs.length > 0) console.error(`fero: still waiting for a server of this project's run ${runOf(project)}. To join a run that is up, start this program with ${runs.map((r) => `${RUN_VAR}=${r}`).join(' or ')}.`)
  })
  opened.then(answered, answered)
}
