// Asking every run on this computer how it is, by its door (cli/DESIGN.md 2.4; server/folder.ts).
import fs from 'node:fs'
import path from 'node:path'
import { type RunState, askRun, doors } from '../server/folder.ts'

/** Every run on this computer, by project. */
export const runs = async (): Promise<RunState[]> => {
  let files: string[]
  try { files = fs.readdirSync(doors()) } catch { return [] }
  const all = await Promise.all(files.filter((f) => f.endsWith('.sock')).map((f) => askRun(path.join(doors(), f))))
  return all.filter((r) => r !== null).sort((a, b) => (a.project < b.project ? -1 : 1))
}

/** The resources a run's servers hold, fero's own left out. */
export const resourcesOf = (r: RunState): string[] =>
  [...new Set(r.servers.flatMap((s) => s.health?.groups ?? []).map((g) => g.name).filter((n) => n !== null && !n.startsWith('#')))].sort() as string[]
