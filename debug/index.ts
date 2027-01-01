// What an app's own tests import, as `fero/debug` (debug/DESIGN.md 1.5).
import { readFile } from 'node:fs/promises'
import { fileURLToPath } from 'node:url'
import { ranOf } from './calls.ts'
import { savedIn } from './saved.ts'
import type { Ran } from './types.ts'

export type { Called, Change, Did, End, Made, Op, Ran, Steps } from './types.ts'

const pathOf = (file: string | URL): string => (typeof file === 'string' ? file : fileURLToPath(file))

/** Runs the saved call in the file `saved` with what the app's file `app` gives its table. No row is changed, and nothing outside is reached. */
export const again = async (saved: string | URL, app: string | URL): Promise<Ran> => {
  const text = await readFile(saved, 'utf8')
  return ranOf(savedIn(text), text, pathOf(app))
}
