// Asking every run on this computer how it is, by its door (cli/DESIGN.md 2.4; server/folder.ts).
import { runOf } from '../server/config.ts'
import { type RunState, askRun, haveDoors } from '../server/folder.ts'

/** A run that is up and did not answer: a server's own thread is held while it starts after a kill. */
export interface Silent { readonly project: string, readonly run: string, readonly home: null }

/** Every run on this computer that is up, by project. */
export const runs = async (): Promise<(RunState | Silent)[]> => {
  const asked = await Promise.all(haveDoors().map(async (project) => ({ project, state: await askRun(project) })))
  return asked.flatMap(({ project, state }) => (state === null ? [] : [state === 'silent' ? { project, run: runOf(project), home: null } : state]))
}

/** The resources a run's servers hold, fero's own left out. */
export const resourcesOf = (r: RunState): string[] =>
  [...new Set(r.servers.flatMap((s) => s.health?.groups ?? []).map((g) => g.name).filter((n) => n !== null && !n.startsWith('#')))].sort() as string[]
