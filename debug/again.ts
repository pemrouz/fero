// A saved call run again with the app's code as it is now (debug/DESIGN.md 2.4), in a process
// of its own that reaches nothing outside: a test can hold a call to what it did.
import { type SpawnOptions, spawn } from 'node:child_process'
import { readFileSync } from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { hasEnd } from './cut.ts'
import type { Forked } from './fork.ts'
import type { Found, Name } from './front.ts'
import type { Difference } from './play.ts'
import { type Saved, savedIn } from './saved.ts'

/** A call run over what it was told then. */
export interface Over {
  /** The first thing it now does another way, or null for none. */
  readonly differs: Difference | null
  /** Whether a second run did the same as the first: a handler that reads the clock or draws a number itself, not through `ctx`, does not. */
  readonly repeats: boolean
}

/** What the app's code did that is no part of its call: what it tried to reach outside, each of which was stopped; and what it `threw` where nothing caught it, with its place, which ends a server's process, or null. */
interface Beside { readonly reached: readonly string[], readonly threw: string | null }

/** What came of a call run again. Where it differs, or its server ended before it did, it is run on to its end over the rows it read then, and `now` is the call as it is so; else that is null. */
export interface Ran extends Over, Omit<Forked, 'now'>, Beside { readonly now: Saved | null }

/** A recording's call as a file keeps it, and the first thing that goes another way for want of a hidden value, or null. */
export interface Kept extends Beside { readonly text: string, readonly hidden: Difference | null }

/** How long the app's file may take to open the resource and the call to run, in ms. */
const LONG = 30_000

const CHILD = fileURLToPath(new URL('./child.ts', import.meta.url))

/** What a child is asked with the app's `file`: to run a saved call again, `on` past what differs; or to keep the one that a front's tape files have under a name, with some values hidden. */
export interface Rerun { readonly file: string, readonly text: string, readonly on: boolean }
export interface Keep { readonly file: string, readonly files: readonly string[], readonly name: Name, readonly hide: readonly string[] }

/** What a child of its own makes of `ask`. What the app prints goes where this process's errors do. */
const childOf = <T>(ask: Rerun | Keep): Promise<T & Beside> => {
  // Node keeps the process from a write to any file, from a program, a worker and native code.
  const options: SpawnOptions = { stdio: ['ignore', 2, 2, 'ipc'], serialization: 'advanced' }
  const child = spawn(process.execPath, ['--permission', '--allow-fs-read=*', '--disable-warning=ExperimentalWarning', CHILD], options)
  return new Promise((ok, no) => {
    const late = setTimeout(() => {
      no(new Error(`${ask.file} did not open the call's resource and run it within ${LONG / 1000} s`))
      child.kill('SIGKILL')
    }, LONG)
    child.on('message', (m: { ran?: T & Beside, error?: string }) => {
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
  if (over.differs === null && hasEnd(savedIn(ask.text))) return { ...over, now: null, lacks: [] }
  const on = await childOf<Forked>({ ...ask, on: true })
  return { ...over, ...on, threw: (over.differs === null ? over.threw : null) ?? on.threw, reached: [...new Set([...over.reached, ...on.reached])] }
}

/** The file that keeps a recording's call, run again with the code it ran with, `app`; each value under a name in `hide` is hidden. */
export const keep = ({ call: { link, ask }, files }: Extract<Found, { call: unknown }>, app: string, hide: readonly string[] = []): Promise<Kept> =>
  childOf({ file: path.resolve(app), files, name: { link, ask }, hide })
