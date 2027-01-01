// A saved call run again with the app's code as it is now (debug/DESIGN.md 2.4), in a process
// of its own that reaches nothing outside: a test can hold a call to what it did.
import { type SpawnOptions, spawn } from 'node:child_process'
import { readFileSync } from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import type { Forked } from './fork.ts'
import type { Difference } from './play.ts'
import type { Saved } from './saved.ts'

/** A call run over what it was told then. */
export interface Over {
  /** The first thing it now does another way, or null for none. */
  readonly differs: Difference | null
  /** Whether a second run did the same as the first: a handler that reads the clock or draws a number itself, not through `ctx`, does not. */
  readonly repeats: boolean
}

/** What came of a call run again. Where it differs, it is run on to its end over the rows it read then, and `now` is the call as it is so; else that is null. */
export interface Ran extends Over, Omit<Forked, 'now'> {
  readonly now: Saved | null
  /** What it tried to reach outside, each of which was stopped. */
  readonly reached: readonly string[]
}

/** How long the app's file may take to open the resource and the call to run, in ms. */
const LONG = 30_000

const CHILD = fileURLToPath(new URL('./child.ts', import.meta.url))

/** What a child is asked: the saved call's text, the app's file, and whether to run on past what differs. */
export interface Ask { readonly text: string, readonly file: string, readonly on: boolean }

/** What a child of its own makes of `ask`. What the app prints goes where this process's errors do. */
const childOf = <T>(ask: Ask): Promise<T & Pick<Ran, 'reached'>> => {
  // Node keeps the process from a write to any file, from a program, a worker and native code.
  const options: SpawnOptions = { stdio: ['ignore', 2, 2, 'ipc'], serialization: 'advanced' }
  const child = spawn(process.execPath, ['--permission', '--allow-fs-read=*', '--disable-warning=ExperimentalWarning', CHILD], options)
  return new Promise((ok, no) => {
    const late = setTimeout(() => {
      no(new Error(`${ask.file} did not open the call's resource and run it within ${LONG / 1000} s`))
      child.kill('SIGKILL')
    }, LONG)
    child.on('message', (m: { ran?: T & Pick<Ran, 'reached'>, error?: string }) => {
      if (m.ran !== undefined) ok(m.ran)
      else if (m.error !== undefined) no(new Error(m.error))
    })
    child.on('error', no)
    child.on('exit', (code) => {
      clearTimeout(late)
      no(new Error(`${ask.file} ended its process, with ${code}, before the call had run`))
    })
    child.send(ask)
  })
}

/** Runs the saved call in the file `saved` with what the app's file `app` gives its resource. */
export const again = async (saved: string, app: string): Promise<Ran> => {
  const ask = { text: readFileSync(saved, 'utf8'), file: path.resolve(app) }
  const over = await childOf<Over>({ ...ask, on: false })
  if (over.differs === null) return { ...over, now: null, lacks: [] }
  const on = await childOf<Forked>({ ...ask, on: true })
  return { ...over, ...on, reached: [...new Set([...over.reached, ...on.reached])] }
}
