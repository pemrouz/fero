// A saved call run again with the app's code as it is now (debug/DESIGN.md 2.4), in a process
// of its own that reaches nothing outside: a test can hold a call to what it did.
import { type SpawnOptions, spawn } from 'node:child_process'
import { readFileSync } from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import type { Difference } from './play.ts'

/** What came of a call run again. */
export interface Ran {
  /** The first thing it now does another way, or null for none. */
  readonly differs: Difference | null
  /** What it tried to reach outside, each of which was stopped. */
  readonly reached: readonly string[]
  /** Whether a second run did the same as the first: a handler that reads the clock or draws a number itself, not through `ctx`, does not. */
  readonly repeats: boolean
}

/** How long the app's file may take to open the resource and the call to run, in ms. */
const LONG = 30_000

const CHILD = fileURLToPath(new URL('./child.ts', import.meta.url))

/** Runs the saved call in the file `saved` with what the app's file `app` gives its resource. What the app prints goes where this process's errors do. */
export const again = (saved: string, app: string): Promise<Ran> => {
  const text = readFileSync(saved, 'utf8'), file = path.resolve(app)
  // Node keeps the process from a write to any file, from a program, a worker and native code.
  const options: SpawnOptions = { stdio: ['ignore', 2, 2, 'ipc'], serialization: 'advanced' }
  const child = spawn(process.execPath, ['--permission', '--allow-fs-read=*', '--disable-warning=ExperimentalWarning', CHILD], options)
  return new Promise<Ran>((ok, no) => {
    const late = setTimeout(() => {
      no(new Error(`${file} did not open the call's resource and run it within ${LONG / 1000} s`))
      child.kill('SIGKILL')
    }, LONG)
    child.on('message', (m: { ran?: Ran, error?: string }) => {
      if (m.ran !== undefined) ok(m.ran)
      else if (m.error !== undefined) no(new Error(m.error))
    })
    child.on('error', no)
    child.on('exit', (code) => {
      clearTimeout(late)
      no(new Error(`${file} ended its process, with ${code}, before the call had run`))
    })
    child.send({ text, file })
  })
}
