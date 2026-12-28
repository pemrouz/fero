// Which run and which resource a command is about (cli/DESIGN.md 1.1, 2.4).
import { type CommandConfig, FIRST, inRun } from '../server/config.ts'
import type { RunState } from '../server/folder.ts'
import { Asked, Failed, type Flag } from './ask.ts'
import { type Runs, resourcesOf, runs } from './door.ts'
import { runNamed, short } from './place.ts'

/** How long a run has to open its resources before a name it lacks is refused, in ms. */
const YOUNG_MS = 3000

export const AS: Flag = { value: '<name>', about: 'which run, when this folder has more than one' }

/** Refuses a project whose run is up and does not answer; `typed` is its name as a command has it. */
const answers = ({ silent }: Runs, typed: string): void => {
  if (silent.some((p) => p === typed || short(p) === typed)) throw new Failed(`${short(typed)} is up and does not answer`, 'Ask again in a moment: a server started after the last was killed can need about 10 s.')
}

/** This folder's run: the one named, else the first, else the only one; undefined when it is not up. */
export const runHere = (up: Runs, c: CommandConfig, as: string | undefined): RunState | undefined => {
  const name = runNamed(c, as)
  const mine = up.all.filter((r) => r.home === c.home?.folder)
  const one = mine.find((r) => r.run === (name ?? FIRST))
  if (one !== undefined) return one
  const project = c.project ?? c.home?.project
  if (project !== undefined) answers(up, inRun(project, name))
  if (name !== undefined) return undefined
  if (mine.length > 1) throw new Asked(`this folder has the runs ${mine.map((r) => r.run).join(' and ')}`, 'Name one with --as.')
  return mine[0]
}

/** A run's names as a person types them: its project, whole or short, and with `--as` without the run in it. */
const namesOf = (r: RunState, as: string | undefined): string[] => {
  if (as !== undefined && r.run !== as) return []
  const names = as === undefined ? [r.project] : [r.project, r.project.replace(`@${as}`, '')]
  return [...new Set([...names, ...names.map(short)])]
}

/** The one of `some` that a typed project means; undefined for none. */
const only = (some: readonly RunState[], typed: string): RunState | undefined => {
  if (some.length > 1) throw new Asked(`${typed} may be ${some.map((r) => `${r.project} in ${r.home}`).join(', or ')}`, 'Name the project whole.')
  return some[0]
}

/** The run a project's name means. */
export const runCalled = (up: Runs, project: string, as: string | undefined): RunState | undefined => {
  const r = only(up.all.filter((x) => namesOf(x, as).includes(project)), project)
  if (r === undefined) answers(up, inRun(project, as))
  return r
}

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
    const own = runHere(up, c, name)
    if (own !== undefined && resourcesOf(own).includes(word)) return { project: own.project, resource: word, run: own }
    const other = only(up.all.filter((r) => namesOf(r, name).some((n) => word.startsWith(`${n}/`))), word)
    const at = other ?? own
    if (at === undefined) {
      const cut = word.lastIndexOf('/')
      if (cut >= 0) {
        const project = inRun(word.slice(0, cut), name)
        answers(up, project)
        return { project, resource: word.slice(cut + 1), run: null }
      }
      if (c.project === undefined) throw new Asked('there is no project here', `Go to a project's folder, or name it too, as in shop/${word}.`)
      return { project: inRun(c.project, name), resource: word, run: null }
    }
    const has = resourcesOf(at)
    // A resource's own name may hold a `/`, so the split is where the project's name ends.
    const resource = other === undefined ? word : word.slice(1 + Math.max(...namesOf(other, name).filter((n) => word.startsWith(`${n}/`)).map((n) => n.length)))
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
