// A call run again with the app's code as it is now (debug/DESIGN.md 2.4), in a process
// of its own that reaches nothing outside: a test can hold a call to what it did.
import { type SpawnOptions, spawn } from 'node:child_process'
import { readFileSync } from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import type { Step } from '../client/src/codec/change.ts'
import { hasEnd } from './cut.ts'
import type { Forked, RowWas } from './fork.ts'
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
export interface Ran extends Over, Omit<Forked, 'now' | 'unread'>, Beside, Printed { readonly now: Saved | null }

/** What the app's code printed in the run that is told of, however often it was run to know. */
interface Printed { readonly printed: string }

/** A call as a file keeps it; the first thing that goes another way once it is run from there, for want of a hidden value, or null; and whether there is none. With other code than it ran with, which a call on a row may be kept with, `same` is null: that is not known. */
export interface Kept extends Beside { readonly text: string, readonly differs: Difference | null, readonly same: boolean | null }

/** How long a child may be busy with no pause, in ms: one that is not says each second that it is there. */
const LONG = 30_000

/** Beside this file, and named as it is: a package has no `.ts`. */
const CHILD = fileURLToPath(new URL(`./child${path.extname(new URL(import.meta.url).pathname)}`, import.meta.url))

/** Where a call is: in the text of a file that keeps it, or under a name in a front's tape files. */
export type From = string | { readonly files: readonly string[], readonly name: Name }
export const fromOf = ({ call: { link, ask }, files }: Extract<Found, { call: unknown }>): From => ({ files, name: { link, ask } })

/** What a child is asked with the app's `file`: to run a call again, `on` past what differs, over those it read and these `rows`; or to keep it, with some values hidden. */
export interface Rerun { readonly file: string, readonly from: From, readonly on: boolean, readonly rows: readonly RowWas[] }
export interface Keep { readonly file: string, readonly from: From, readonly hide: readonly string[] }

/** What a child of its own makes of `ask`. Where it makes nothing, what the app printed goes where this process's errors do. */
const childOf = <T>(ask: Rerun | Keep): Promise<T & Beside & Printed> => {
  // Node keeps the process from a write to any file, from a program, a worker and native code.
  const options: SpawnOptions = { stdio: ['ignore', 2, 2, 'ipc'], serialization: 'advanced' }
  const child = spawn(process.execPath, ['--permission', '--allow-fs-read=*', '--disable-warning=ExperimentalWarning', CHILD], options)
  return new Promise((ok, fail) => {
    let printed = ''
    const no = (e: Error): void => {
      process.stderr.write(printed)
      printed = ''
      fail(e)
    }
    const late = setTimeout(() => {
      no(new Error(`${ask.file} came to no end: it was busy for ${LONG / 1000} s with no pause`))
      child.kill('SIGKILL')
    }, LONG)
    child.on('message', (m: { ran?: T & Beside, error?: string, printed?: string }) => {
      late.refresh()
      if (m.printed !== undefined) printed += m.printed
      else if (m.ran !== undefined) {
        ok({ ...m.ran, printed })
        printed = ''
      } else if (m.error !== undefined) no(new Error(m.error))
    })
    child.on('error', no)
    // Its end may be known before its last word has come: `close` is after both.
    child.on('close', (code) => {
      clearTimeout(late)
      no(new Error(`${ask.file} ended its process, with ${code}, before the call had run`))
    })
    child.send(ask)
  })
}

/** The rows there were under a key when the call began; null where that is not known. */
export type RowsAt = (key: readonly Step[]) => readonly RowWas[] | null

/**
 * Runs a call with what the app's file `app` gives its resource; `ended`, whether it did then. What
 * changed code goes by and the call does not tell is looked up in `rowsAt`, and the code run on again over that too.
 */
export const rerun = async (from: From, ended: boolean, app: string, rowsAt: RowsAt = () => null): Promise<Ran> => {
  const ask = { from, file: path.resolve(app) }, over = await childOf<Over>({ ...ask, on: false, rows: [] })
  if (over.differs === null && ended) return { ...over, now: null, lacks: [] }
  const rows: RowWas[] = [], looked = new Map<string, boolean>()
  const found = (keys: readonly (readonly Step[])[]): boolean => {
    const had = rows.length
    for (const key of keys) {
      const name = JSON.stringify(key)
      if (looked.has(name)) continue
      const there = rowsAt(key)
      looked.set(name, there !== null)
      rows.push(...there ?? [])
    }
    return rows.length > had
  }
  for (;;) {
    const on = await childOf<Forked>({ ...ask, on: true, rows })
    if (found([...on.unread, ...on.lacks])) continue
    const { unread, lacks, ...rest } = on
    return {
      ...over, ...rest, lacks: lacks.filter((key) => looked.get(JSON.stringify(key)) !== true),
      threw: (over.differs === null ? over.threw : null) ?? on.threw, reached: [...new Set([...over.reached, ...on.reached])],
    }
  }
}

/** Runs the saved call in the file `saved` with what the app's file `app` gives its resource. */
export const again = async (saved: string, app: string): Promise<Ran> => {
  const text = readFileSync(saved, 'utf8')
  return rerun(text, hasEnd(savedIn(text)), app)
}

/** The file that keeps a call, run again with the code it ran with, `app`; each value under a name in `hide` is hidden. */
export const keep = async (from: From, app: string, hide: readonly string[] = []): Promise<Kept> => {
  const { printed, ...kept } = await childOf<Omit<Kept, keyof Beside>>({ file: path.resolve(app), from, hide })
  return kept
}
