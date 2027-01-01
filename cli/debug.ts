// `fero debug` (cli/DESIGN.md 2.7): what happened to a row, read from the folder of a run that is up
// or has ended, or from the file of one call. No server is asked, and nothing is written but that file.
import { once } from 'node:events'
import fs from 'node:fs'
import path from 'node:path'
import readline from 'node:readline/promises'
import type { Case } from '../debug/calls.ts'
import type { Which } from '../debug/types.ts'
import type { Folders } from '../debug/words.ts'
import { FIRST, nearest } from '../server/config.ts'
import { folderOf } from '../server/folder.ts'
import { type Ask, Asked, type Command, Failed, type Words, flagsOf, read, usage } from './ask.ts'
import { codeOf, withCode } from './code.ts'
import { runs } from './door.ts'
import { AS, elsewhere, own } from './find.ts'
import { flat, json, note, say, sayAll, table, wrong } from './out.ts'
import { homeOf, runNamed, settings, short } from './place.ts'
import { entries, keptText, ranText, rowText, story } from './story.ts'

/** The library, which no other command waits for. */
const library = (): Promise<typeof import('../debug/words.ts')> => import('../debug/words.ts')

/** A debugger on one saved call, by its file's text. */
const caseOf = async (text: string): Promise<Case> => new (await import('../debug/calls.ts')).Case(text)

/** How many of a whole resource's last entries are listed. */
const LAST = 50

/** How many characters a watch of a whole resource keeps for a row's name, so that its lines stand below each other. */
const ROW = 6

/** What is read: a run's folder, or, where that is null, a saved call's file; and what of it is asked about. */
interface Place { readonly folder: string | null, readonly file: string, readonly which: Which }

/** How a saved call's file ends. */
const CASE = '.case'

/** Whether a run was ever in `folder`. */
const isRun = (folder: string): boolean => fs.existsSync(path.join(folder, 'run.json'))

/** This folder's run that is meant where none that is up is: the one named, else the first, else the only one there was. */
const ended = (home: string, named: string | undefined): string => {
  const all = path.dirname(folderOf(home, FIRST)), were = fs.existsSync(all) ? fs.readdirSync(all).filter((run) => isRun(path.join(all, run))) : []
  const run = named ?? (were.length === 1 ? were[0] as string : FIRST)
  if (were.includes(run)) return run
  throw were.length === 0 || named !== undefined ? new Asked(`this folder has no run ${run} yet`, 'Start one with fero run, or name the folder of another.')
    : new Asked(`this folder had the runs ${were.join(' and ')}`, 'Name one with --as.')
}

/** What the words name: a file that ends `.case` is a saved call, a path a run's folder, anything else a resource. */
const placeOf = async ([word = '', ...more]: readonly string[], as: string | undefined): Promise<Place> => {
  if (word.endsWith(CASE)) {
    if (!fs.existsSync(word)) throw new Asked(`there is no file ${word}`, 'Name a call that save kept.')
    if (as !== undefined) throw new Asked('--as picks a run', `${word} is one call: leave --as out.`)
    if (more.length > 0) throw new Asked(`${word} is one call, and has no ${JSON.stringify(more[0])}`, `Type fero debug ${word}`)
    return { folder: null, file: word, which: {} }
  }
  const place = (folder: string, resource: string, row: readonly string[]): Place => ({ folder, file: '', which: { table: resource, ...(row.length === 0 ? { last: LAST } : { row }) } })
  if (/^\.{0,2}\/|(^|\/)\.fero(\/|$)/.test(word)) {
    const [resource, ...row] = more
    if (!isRun(word)) throw new Asked(`${word} is not the folder of a run`, 'Name one such as .fero/1.')
    if (resource === undefined) throw new Asked('which resource?', `Name it after the folder: fero debug ${word} orders.`)
    if (as !== undefined) throw new Asked('--as picks a run by its name', `${word} is one already: leave --as out.`)
    return place(word, resource, row)
  }
  const c = settings(), up = await runs(), there = elsewhere(up, word, as)
  if (there !== undefined) return place(there.run.dir, there.resource, more)
  // A project that is not up is known by its folder alone.
  const mine = [c.home?.project, short(c.home?.project ?? '')].find((p) => p !== undefined && word.startsWith(`${p}/`))
  if (c.home === null && word.includes('/')) throw new Asked(`no run of ${word.slice(0, word.lastIndexOf('/'))} is up`, 'Name the folder of one that ended, as in fero debug ~/shop/.fero/1 orders.')
  const home = homeOf(c).folder, run = own(up, c, as)?.run ?? ended(home, runNamed(c, as))
  return place(folderOf(home, run), mine === undefined ? word : word.slice(mine.length + 1), more)
}

/** A file's name that no file has yet: `sell-o-1.case`, `sell-o-1-2.case`. */
const freeName = (base: string): string => {
  for (let i = 1; ; i++) {
    const name = `${base}${i === 1 ? '' : `-${i}`}${CASE}`
    if (!fs.existsSync(name)) return name
  }
}

/** What ends a watch: how a person is told of it, and its coming. */
interface Ends { readonly by: string, come(): Promise<unknown> }

/** One debugging: what is read, and the numbers it has given entries. */
class Session {
  readonly #folders: Folders | Case
  readonly #which: Which
  readonly #json: boolean
  readonly #ats: string[] = []
  readonly #numbers = new Map<string, number>()
  readonly #folder: string | null
  /** The run's servers by address, in its own order. */
  readonly #hosts: readonly string[]

  constructor(folders: Folders | Case, { folder, which }: Place, asJson: boolean) {
    this.#folders = folders
    this.#which = which
    this.#json = asJson
    this.#folder = folder
    this.#hosts = folder === null ? [] : (JSON.parse(fs.readFileSync(path.join(folder, 'run.json'), 'utf8')) as { hosts?: string[] }).hosts ?? []
  }

  /** An entry's number, given when it is first named and kept. */
  readonly #number = (at: string): string => {
    let n = this.#numbers.get(at)
    if (n === undefined) this.#numbers.set(at, n = this.#ats.push(at))
    return `#${n}`
  }

  /** What the folder answers of the entry a word names: `3`, `#3`, or its own name. */
  async #of<A>(word: string, ask: (at: string) => A | Promise<A>): Promise<A> {
    const n = /^#?(\d+)$/.exec(word)?.[1], at = n !== undefined ? this.#ats[Number(n) - 1] : word.includes('/') ? word : undefined
    if (at === undefined) throw new Asked(`there is no ${word}`, 'See their numbers with list.')
    try { return await ask(at) } catch (e) {
      if (!(e instanceof (await library()).NotHere)) throw e
      throw new Asked(e.message.replace(at, n === undefined ? word : `#${n}`), 'See what there is with list, and what came of one with show.')
    }
  }

  readonly #server = (address: string | null): string => {
    const i = address === null ? -1 : this.#hosts.indexOf(address)
    return i < 0 ? address ?? 'a server' : `server ${i + 1}`
  }

  #tell<A>(answer: A, text: (a: A) => readonly string[]): void { if (this.#json) say(json(answer)); else sayAll(text(answer).map(flat)) }

  /** Reads what is new since the last look. */
  more(): void { this.#folders.more() }

  /** Lists the entries asked about, those that hold all of `words`; `quiet`, for their numbers alone. */
  list(words: readonly string[], quiet = false): void {
    const list = this.#folders.list({ ...this.#which, words }), lines = entries(this.#folder === null ? { ...list, recorded: 0 } : list, this.#number, this.#which.row ?? [], process.stdout.columns)
    if (!quiet) this.#tell(list, () => (lines.length > 0 ? lines : [words.length === 0 ? 'nothing here yet' : `no line here has ${words.join(' and ')}`]))
  }

  /** The words there are. */
  help(): void {
    const words = WORDS.flatMap((w) => [{ word: usage(w), about: w.about }, ...flagsOf(w.flags).map(([word, about]) => ({ word: `  ${word}`, about }))])
    this.#tell(words, () => [...table(['', ''], words.map((w) => [`  ${w.word}`, w.about])).slice(1), '  Ctrl-D ends it.'])
  }

  async show(word: string): Promise<void> { this.#tell(await this.#of(word, (at) => this.#folders.show(at)), (a) => story(a, this.#number, this.#server)) }
  async row(word: string): Promise<void> { this.#tell(await this.#of(word, (at) => this.#folders.row(at)), (a) => rowText(a, this.#number)) }

  /** Runs a call again with the code in the file `named`, or in the run's own. */
  async run(word: string, named: string | undefined): Promise<void> {
    const { entry } = await this.#of(word, (at) => this.#folders.show(at)), file = await codeOf(this.#folder, named)
    this.#tell(await withCode(file, this.#of(word, (at) => this.#folders.run(at, file))), (a) => ranText(entry, a, file, this.#number))
  }

  /** Keeps a call in a new file of this folder, the values under each name in `hide` hidden. */
  async save(word: string, named: string | undefined, hide: readonly string[]): Promise<void> {
    const file = await codeOf(this.#folder, named)
    const hint = hide.length > 0 ? `See the names it holds with save ${word}.` : `Name the code that it ran with, as in save ${word} --with server.ts.`
    const { text, ...kept } = await withCode(file, this.#of(word, (at) => this.#folders.save(at, file, hide)), hint)
    // Named by what the file says, as its row may be hidden.
    const [entry] = (await caseOf(text)).list().entries, name = freeName([entry?.call?.method, ...entry?.row ?? []].join('-').replace(/[^\w.-]+/g, '_'))
    fs.writeFileSync(name, text, { flag: 'wx' })
    this.#tell({ file: name, ...kept }, () => keptText(name, { text, ...kept }, file, hide))
  }

  /** Each entry that ends from now on, those that hold all of `words`, until `ends`. */
  async watch(words: readonly string[], ends: Ends): Promise<void> {
    if (this.#folder === null) throw new Asked('a saved call has no more lines to come', 'Watch a run: fero debug orders.')
    const { last: _, ...which } = this.#which, stop = new AbortController()
    note(`watching ${[which.table, ...which.row ?? []].join(' ')}; ${ends.by} stops it`)
    void ends.come().then(() => { stop.abort() })
    for await (const e of this.#folders.watch({ ...which, words }, stop.signal)) this.#tell(e, () => entries({ entries: [e], recorded: e.time }, this.#number, which.row ?? [], process.stdout.columns, which.row === undefined ? ROW : 0))
  }
}

/** A word inside `fero debug`. */
interface Inside extends Words { run(s: Session, ask: Ask, ends: Ends): Promise<void> | void }

const WITH = { value: '<file>', about: 'the code, where it is not the file the run started with' }

const WORDS: readonly Inside[] = [
  { name: 'list', words: '[word...]', about: 'the lines again, or those with these names or values in them', inside: true, run: (s, { names }) => { s.list(names) } },
  { name: 'show', words: '<number>', about: 'one line step by step: what it read, tried and answered', inside: true, run: (s, { names: [n = ''] }) => s.show(n) },
  { name: 'row', words: '<number>', about: 'the row right after it', inside: true, run: (s, { names: [n = ''] }) => s.row(n) },
  {
    name: 'run', words: '<number>', about: 'the same call on your code as it is now; it changes no row', inside: true,
    flags: { with: WITH },
    run: (s, { names: [n = ''], flags }) => s.run(n, flags['with']),
  },
  {
    name: 'save', words: '<number>', about: 'that call in a small file, to send or to keep as a test', inside: true,
    flags: { with: WITH, hide: { value: '<name>', about: 'keep a stand-in for each value under that name; for more, card,name' } },
    run: (s, { names: [n = ''], flags }) => s.save(n, flags['with'], flags['hide']?.split(',') ?? []),
  },
  { name: 'watch', words: '[word...]', about: 'new lines as they end', inside: true, run: (s, { names }, ends) => s.watch(names, ends) },
  { name: 'help', words: '', about: 'these words', inside: true, run: (s) => { s.help() } },
]

/** Does what one line asks, its words in quotes as one. */
const obey = async (s: Session, line: string, ends: Ends): Promise<void> => {
  const [name, ...words] = [...line.matchAll(/(?:"[^"]*"|'[^']*'|\S)+/g)].map(([w]) => w.replace(/"([^"]*)"|'([^']*)'/g, '$1$2'))
  if (name === undefined) return
  const w = WORDS.find((x) => x.name === name)
  if (w === undefined) {
    const near = nearest(name, WORDS.map((x) => x.name))
    throw new Asked(`fero debug has no word ${name}`, near === null ? 'See them with help.' : `Did you mean ${near}?`)
  }
  await w.run(s, read(w, words), ends)
}

/** In a script a watch goes on until it is told to stop. */
const SIGNAL: Ends = { by: 'Ctrl-C', come: () => Promise.race([once(process, 'SIGINT'), once(process, 'SIGTERM')]) }

/** Takes lines until Ctrl-D. What one could not do is said, and the next is waited for. */
const prompt = async (s: Session): Promise<void> => {
  const asks = readline.createInterface({ input: process.stdin, output: process.stdout, prompt: '> ' }), lines = asks[Symbol.asyncIterator]()
  let over = false, held = false
  asks.once('close', () => { over = true })
  /** The line that is waited for, until it is taken. */
  let next: Promise<IteratorResult<string>> | null = null
  const line = (): Promise<IteratorResult<string>> => next ??= lines.next()
  const ends: Ends = {
    by: 'enter', come: async () => {
      const off = new AbortController()
      const typed = await Promise.race([line(), once(asks, 'SIGINT', off).then(() => null)]).finally(() => { off.abort() })
      // Enter alone ends the watch, and is done with; a word ends it, and is obeyed next.
      if (typed?.value === '') next = null
      else held = typed !== null
    },
  }
  try {
    for (;;) {
      // Lines that were typed before Ctrl-D are still to come.
      if (!over && !held) asks.prompt()
      const { done, value } = await line()
      next = null
      held = false
      if (done === true) break
      try {
        s.more()
        await obey(s, value, ends)
      } catch (e) {
        if (!(e instanceof Asked)) throw e
        wrong(e.message, e.hint)
      }
    }
  } finally { asks.close() }
  // Ctrl-D leaves the terminal on the prompt's own line.
  say('')
}

/** The saved call in `file`. */
const saved = async (file: string): Promise<Case> => {
  try { return await caseOf(fs.readFileSync(file, 'utf8')) } catch (e) {
    if (!(e instanceof Error)) throw e
    throw new Failed(`${file}: ${e.message}`, 'Name a file that save wrote.')
  }
}

export const debug: Command = {
  name: 'debug',
  words: '<resource or folder> [row...]',
  about: 'what happened to a row: who asked, what it did, and the same on your code as it is now',
  flags: { as: AS, do: { value: '<words>', about: 'do this one thing and end, as in --do "show 3"' }, with: { value: '<file>', about: 'run a saved call with this code, and end' } },
  more: [
    'fero debug orders o-1                         every change to that row, then a prompt: help shows its words',
    'fero debug orders                             the last changes of every row',
    'fero debug orders o-1 --do "show 3" --json    one answer, for a script',
    'fero debug orders --do "watch refused"        each call or write that is refused, as it ends',
    'fero debug .fero/2 orders                     a run by its folder, up or ended',
    'fero debug sell-o-1.case --with server.ts     a call that save kept, run with this code',
  ],
  run: async (ask) => {
    const place = await placeOf(ask.names, ask.flags['as']), code = ask.flags['with']
    if (code !== undefined && place.folder !== null) throw new Asked('--with is for a saved call', `Name the line too, as in --do "run 3 --with ${code}".`)
    const line = ask.flags['do']
    if (code !== undefined && line !== undefined) throw new Asked('--with and --do both say what to do', 'Give one of them.')
    const { Folders, NoTable } = await library()
    const folders = place.folder === null ? await saved(place.file) : new Folders([place.folder]), s = new Session(folders, place, ask.json)
    try {
      s.list([], line !== undefined || code !== undefined)
      if (code !== undefined) await s.run('1', code)
      else if (line !== undefined) await obey(s, line, SIGNAL)
      else if (!ask.json && process.stdin.isTTY && process.stdout.isTTY) await prompt(s)
      return 0
    } catch (e) {
      if (e instanceof NoTable) throw new Asked(`this run has no ${place.which.table}`, e.tables.length === 0 ? 'Nothing was ever written in it.' : `It has ${e.tables.join(', ')}.`)
      throw e
    } finally { folders.close() }
  },
}
