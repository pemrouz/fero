// Asking every run on this computer how it is, by its door (cli/DESIGN.md 2.4; server/folder.ts).
import { type RunState, askRun, haveDoors } from '../server/folder.ts'

/** Every run on this computer that is up, by project. */
export interface Runs {
  readonly all: readonly RunState[]
  /** The projects of those that did not answer: a server's own thread is held while it starts after a kill. */
  readonly silent: readonly string[]
}

/** Asks every run how it is. */
export const runs = async (): Promise<Runs> => {
  const asked = await Promise.all(haveDoors().map(async (project) => ({ project, state: await askRun(project) })))
  return {
    all: asked.map((r) => r.state).filter((s) => s !== null && s !== 'silent').sort((a, b) => (a.project < b.project ? -1 : 1)),
    silent: asked.filter((r) => r.state === 'silent').map((r) => r.project),
  }
}

/** The resources a run's servers hold, fero's own left out. */
export const resourcesOf = (r: RunState): string[] =>
  [...new Set(r.servers.flatMap((s) => s.health?.groups ?? []).map((g) => g.name).filter((n) => n !== null && !n.startsWith('#')))].sort() as string[]
