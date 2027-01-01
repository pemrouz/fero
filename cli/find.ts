// Which run and which resource a command is about (cli/DESIGN.md 1.1, 2.4).
import { type CommandConfig, FIRST, inRun } from '../server/config.ts'
import type { RunState } from '../server/folder.ts'
import { Asked, Failed, type Flag } from './ask.ts'
import { type Silent, resourcesOf, runs } from './door.ts'
import { runNamed, short } from './place.ts'

/** How long a run has to open its resources before a name it lacks is refused, in ms. */
const YOUNG_MS = 3000

export const AS: Flag = { value: '<name>', about: 'which run, when this folder has more than one' }

type Up = RunState | Silent

/** The run a command is to ask: one that does not answer is refused. */
const answering = (r: Up | undefined): RunState | undefined => {
  if (r?.home === null) throw new Failed(`${short(r.project)} is up and does not answer`, 'Ask again in a moment: a server waits about 10 s for the rows of one killed before a reboot or in another container.')
  return r
}

/** This folder's run: the one named, else the first, else the only one; undefined when it is not up. */
export const own = (up: readonly Up[], c: CommandConfig, as: string | undefined): Up | undefined => {
  const name = runNamed(c, as)
  const project = c.project ?? c.home?.project
  const mine = up.filter((r) => (r.home === null ? project !== undefined && r.project === inRun(project, r.run) : r.home === c.home?.folder))
  const one = mine.find((r) => r.run === (name ?? FIRST))
  if (one !== undefined || name !== undefined) return one
  if (mine.length > 1) throw new Asked(`this folder has the runs ${mine.map((r) => r.run).join(' and ')}`, 'Name one with --as.')
  return mine[0]
}

/** A run's names as a person types them: its project, whole or short, and with `--as` without the run in it. */
const namesOf = (r: Up, as: string | undefined): string[] => {
  if (as !== undefined && r.run !== as) return []
  const names = as === undefined ? [r.project] : [r.project, r.project.replace(`@${as}`, '')]
  return [...new Set([...names, ...names.map(short)])]
}

/** The one of `some` that a typed project means; undefined for none. */
const only = (some: readonly Up[], typed: string): Up | undefined => {
  if (some.length > 1) throw new Asked(`${typed} may be ${some.map((r) => `${r.project}${r.home === null ? ', which does not answer' : ` in ${r.home}`}`).join(', or ')}`, 'Name the project whole.')
  return some[0]
}

/**
 * The run whose project a word begins with, and what is after it: a resource's own name may hold a
 * `/`, so the split is where the project's name ends.
 */
export const elsewhere = (up: readonly Up[], word: string, as: string | undefined): { readonly run: RunState, readonly resource: string } | undefined => {
  const before = (r: Up): string[] => namesOf(r, as).filter((n) => word.startsWith(`${n}/`))
  const one = only(up.filter((r) => before(r).length > 0), word), run = answering(one)
  return one === undefined || run === undefined ? undefined : { run, resource: word.slice(1 + Math.max(...before(one).map((n) => n.length))) }
}

/** This folder's run, as `own` finds it. */
export const runHere = (up: readonly Up[], c: CommandConfig, as: string | undefined): RunState | undefined => answering(own(up, c, as))

/** The run a project's name means. */
export const runCalled = (up: readonly Up[], project: string, as: string | undefined): RunState | undefined =>
  answering(only(up.filter((r) => namesOf(r, as).includes(project)), project))

/** Which resource a word names, of which project, and the run that has it. */
export interface Target { readonly project: string, readonly resource: string, readonly run: RunState | null }

/**
 * The word's resource (1.1): one of this folder's run, else `project/resource`. A run that has no
 * such resource refuses it, since a client would wait for it for ever.
 */
export const find = async (word: string, c: CommandConfig, as: string | undefined): Promise<Target> => {
  const began = Date.now()
  const name = runNamed(c, as)
  for (;;) {
    const up = await runs()
    const here = own(up, c, name)
    if (here !== undefined && here.home !== null && resourcesOf(here).includes(word)) return { project: here.project, resource: word, run: here }
    const other = elsewhere(up, word, name), at = other?.run ?? answering(here)
    if (at === undefined) {
      const cut = word.lastIndexOf('/')
      if (cut >= 0) return { project: inRun(word.slice(0, cut), name), resource: word.slice(cut + 1), run: null }
      if (c.project === undefined) throw new Asked('there is no project here', `Go to a project's folder, or name it too, as in shop/${word}.`)
      return { project: inRun(c.project, name), resource: word, run: null }
    }
    const has = resourcesOf(at), resource = other?.resource ?? word
    if (has.includes(resource)) return { project: at.project, resource, run: at }
    const works = at.servers.some((s) => s.state === 'up' && s.health !== null)
    // A run just started, or its servers starting again, has a moment to open what it holds.
    if (works ? Date.now() - at.since > YOUNG_MS : Date.now() - began > YOUNG_MS || at.servers.every((s) => s.state === 'down' && Date.now() - s.since > YOUNG_MS)) {
      if (!works) throw new Failed(`no server of ${short(at.project)} is up`, 'See what they said with fero logs.')
      throw new Asked(`${short(at.project)} has no resource ${resource}`, has.length === 0 ? 'It has opened none yet.' : `It has ${has.join(', ')}.`)
    }
    await new Promise((resolve) => { setTimeout(resolve, 100) })
  }
}
