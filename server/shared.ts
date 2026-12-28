// What a process shares among the resources it opens (spec/SHELL.md 2.12): one server and one
// client at most. An open that needs one and finds none starts it here. Each ends by itself with
// the last resource opened on it: the shell sees to the server (shell.ts), live.ts to the client.
//
// A server with its place set (`hosts`, `me`, `dir`) starts at once, in the open's own call. One
// that takes its place in its project's folder (folder.ts) asks the system first, and every open
// made meanwhile waits for it.
import type { Client } from '../client/src/client.ts'
import { codeNumber } from '../client/src/codec/code.ts'
import { FeroError, refused } from '../client/src/error.ts'
import { theClient } from '../client/src/index.ts'
import { liveClient, startClient } from '../client/src/live.ts'
import { type FolderSettings, type OpenConfig, type Runs, FIRST, inRun, unlike } from './config.ts'
import { BESIDE, inFolder } from './folder.ts'
import type { Settings } from './line.ts'
import type { Main } from './main.ts'
import { type Health, health, settingsNow, startShell } from './shell.ts'

let starting: Promise<Main> | null = null
/**
 * The run its folder gave this process, kept for its life: its next server goes on with the same
 * rows, and its client is that run's. `said` is the project as the config has it, `project` the run's.
 */
let mine: { readonly run: string, readonly said: string, readonly project: string } | null = null

/** The run of its folder this process serves or served; undefined for none. */
export const runNow = (): string | undefined => mine?.run

/** A server's start under way, or null. */
export const startsNow = (): Promise<Main> | null => starting

/** What this process runs with now (`config-cascade.3`). `listen` is true: a live server always listens. */
export const runsNow = (): Runs => {
  // As a call would give it.
  const said = <T extends { readonly project: string }>(x: T): T => (x.project === mine?.project ? { ...x, project: mine.said } : x)
  const s = settingsNow()
  const c = liveClient()
  return { server: s === null ? null : { ...said(s), listen: true }, client: c === null ? null : said({ project: c.project }) }
}

/** Starts the shell. What the addon refuses is a FeroError (`error-shape.1`): its error names the code and says why. */
const start = (s: Settings, name: string, hint: string, ended?: () => void): Main => {
  try {
    return startShell(s, ended)
  } catch (e) {
    const { code } = e as { code?: unknown }
    if (!(e instanceof Error) || typeof code !== 'string' || codeNumber(code) === 0) throw e
    throw refused(code, name, { detail: e.message.replace(/^fero: [\w-]+ \(\d+\): /, ''), ...(code === 'config' ? { hint } : {}) })
  }
}

/** Starts this process's server, or joins the start under way. A start that fails throws or rejects, and leaves nothing. */
export const startServer = (s: Settings | FolderSettings, name: string): Main | Promise<Main> => {
  if (starting !== null) return starting
  if (!('home' in s)) return start(s, name, 'Check the server\'s hosts, me and dir.')
  starting = startInFolder(s, name).finally(() => { starting = null })
  return starting
}

const startInFolder = async (s: FolderSettings, name: string): Promise<Main> => {
  // This process's client is in one run: the first, when none was named.
  const client = liveClient()
  const run = s.run ?? mine?.run ?? (client === null ? undefined : FIRST)
  const other = unlike({ project: inRun(s.project, run) }, { server: null, client }, name)
  if (other !== null) throw other
  const at = await inFolder({ ...s, run }, name)
  try {
    const m = start(at.settings, name, `If the run's rows are another project's, ${BESIDE}.`, at.end)
    mine = { run: at.run, said: inRun(s.project, s.run), project: at.settings.project }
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
  const project = settingsNow()?.project ?? c.project()
  if (project instanceof FeroError) throw project
  return startClient(project === mine?.said ? mine.project : project)
}
