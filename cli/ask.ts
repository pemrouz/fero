// The words of one command line, read (cli/DESIGN.md 1.1): which command, its names, its flags.
// Nothing here runs a command or prints: a mistake is an `Asked` error, which ends 2.

import { nearest } from '../server/config.ts'

/** A mistake in what was typed: nothing was changed, and the process ends 2. */
export class Asked extends Error {
  /** What to do next. */
  readonly hint: string
  constructor(what: string, hint: string) {
    super(what)
    this.hint = hint
  }
}

/** What was asked could not be done, and the process ends 1. */
export class Failed extends Asked {}

/** A flag a command takes: with `value`, the word that stands for its value in the help; with `was`, the name it had. */
export interface Flag { readonly about: string, readonly value?: string, readonly was?: string }

/** One command's words. Its name is written here and nowhere else (2.1). */
export interface Words {
  readonly name: string
  /** Its words, as the help shows them: `<needed>`, `[left out]`, `...` for any more. */
  readonly words: string
  /** One line, for the list of commands. */
  readonly about: string
  readonly flags?: Readonly<Record<string, Flag>>
  /**
   * Which words are the user's program's, to be handed on as they are: those after a `--`, or
   * all from the first name on.
   */
  readonly passes?: 'after --' | 'from the first name'
  /** It is typed inside another command, with no `fero` before it and no flag every command takes (2.7). */
  readonly inside?: true
  /** More lines for `fero help <command>`: examples, mostly. */
  readonly more?: readonly string[]
}

/** One command. */
export interface Command extends Words {
  /** Runs it, and gives the exit code. */
  run(ask: Ask): Promise<number>
}

/** A command's words, read. */
export interface Ask {
  readonly names: readonly string[]
  /** A flag's value, `''` for one that takes none, undefined when it was not given. */
  readonly flags: Readonly<Record<string, string | undefined>>
  /** The settings (`--fero.<key>`), as they were typed: the config's to read (SURFACE 5.7). */
  readonly settings: readonly string[]
  /** The words after `--`: the user's file's. */
  readonly rest: readonly string[]
  readonly json: boolean
}

/** The flags every command takes. */
export const COMMON: Readonly<Record<string, Flag>> = {
  json: { about: 'print what a program reads' },
  help: { about: 'show this' },
}

const SETTING = /^--fero(\.|=|$)/i

/** A command as it is called: `fero set`, and `show` inside `fero debug`. */
const called = (c: Words): string => `${c.inside === true ? '' : 'fero '}${c.name}`

/** How a command is typed, whole. */
export const usage = (c: Words): string => `${called(c)}${c.words === '' ? '' : ` ${c.words}`}`

/** Each flag as it is typed, and what it does. */
export const flagsOf = (flags: Words['flags'] = {}): [typed: string, about: string][] => Object.entries(flags).map(([k, f]) => [`--${k}${f.value === undefined ? '' : ` ${f.value}`}`, f.about])

/** How many names a command needs, and how many it takes. */
const room = (words: string): { least: number, most: number } => {
  const all = words.split(' ').filter((w) => w !== '')
  return { least: all.filter((w) => w.startsWith('<')).length, most: words.includes('...') ? Infinity : all.length }
}

/** Reads the words after the command's name. */
export const read = (c: Words, words: readonly string[]): Ask => {
  const names: string[] = []
  const flags: Record<string, string | undefined> = {}
  const settings: string[] = []
  const known = { ...c.flags, ...(c.inside === true ? {} : COMMON) }
  const all = c.passes === 'from the first name'
  const end = words.indexOf('--')
  const mine = end < 0 ? words : words.slice(0, end)
  const rest = end < 0 ? [] : words.slice(end + 1)
  for (let i = 0; i < mine.length; i++) {
    const w = mine[i] as string
    if (!w.startsWith('-') || w === '-' || !Number.isNaN(Number(w))) {
      if (all) return { names: words.slice(i), flags, settings, rest: [], json: flags['json'] !== undefined }
      names.push(w)
      continue
    }
    if (SETTING.test(w)) {
      settings.push(w)
      // As the config reads it: the next word is its value unless that starts with `-`.
      const next = mine[i + 1]
      if (!w.includes('=') && next !== undefined && !next.startsWith('-')) { settings.push(next); i++ }
      continue
    }
    const at = w.indexOf('=')
    const typed = at < 0 ? w : w.slice(0, at)
    const name = typed === '-h' ? 'help' : typed.replace(/^--/, '')
    const flag = Object.hasOwn(known, name) ? known[name] : undefined
    if (flag === undefined) {
      const near = Object.keys(known).find((k) => known[k]?.was === name) ?? nearest(name, Object.keys(known))
      throw new Asked(`${usage(c)} has no flag ${typed}`, `${near === null ? `See ${c.inside === true ? 'help' : `fero help ${c.name}`}.` : `Did you mean --${near}?`}${c.passes === undefined ? ` Put -- before a word that starts with a dash.` : ''}`)
    }
    if (Object.hasOwn(flags, name)) throw new Asked(`--${name} was given twice`, 'Give it once.')
    if (flag.value === undefined) {
      if (at >= 0) throw new Asked(`--${name} takes no value`, `Give --${name} alone.`)
      flags[name] = ''
      continue
    }
    const value = at >= 0 ? w.slice(at + 1) : mine[++i]
    if (value === undefined || value === '') throw new Asked(`--${name} needs a value`, `Give it as --${name} ${flag.value}.`)
    flags[name] = value
  }
  if (c.passes !== 'after --') names.push(...rest.splice(0))
  const { least, most } = room(c.words)
  if (flags['help'] === undefined) {
    if (names.length < least) throw new Asked(`${called(c)} needs more words`, `Type ${usage(c)}`)
    if (names.length > most) throw new Asked(`${called(c)} takes no ${JSON.stringify(names[most])}`, `Type ${usage(c)}`)
  }
  return { names, flags, settings, rest, json: flags['json'] !== undefined }
}
