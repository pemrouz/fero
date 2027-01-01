// The config reader (spec/SURFACE.md 2.9, spec/CONFIG.md): the one file that reads flags, `FERO_`
// variables and `fero.opt.ts` files (`config-cascade.1`).
//
// A key's value comes from the first of six layers that holds it: a flag (`--fero.<key>`), the
// call, a variable (`FERO_<KEY>`), the project's `fero.opt.ts`, the home folder's, then the
// default (v4's order). Inside each layer but the call, this resource's name rung
// (`--fero.orders.server`, `FERO_ORDERS_SERVER`, `{ orders: { server } }`) comes before the
// global one. `FERO_CONFIG=off`, v4's switch (V4-10), makes every entry read its call alone,
// with no flag, other variable or file read. Each key names the layers that may carry it, and a key met in another layer, a
// key no row holds, or a bad value is refused `config`, naming the key and the layer
// (`config-cascade.2`); so is a `server: true` above a `false` that any rung of the resource
// holds, since `server: false` keeps it a client from any layer (V4-10's sticky pin, which
// open.ts also holds against a server's key in the call). A process key in the call unlike what
// this process already runs with is refused `config` too (`config-cascade.3`, `unlike`).
//
// `fero(name, opts)` reads it through open.ts at each open, which under a test world gives it
// the call alone (pick 5), so a seed never reads the machine's variables or files; and the
// command line reads through it. A browser loads the client's open alone, which reads its call
// alone: this file names Node's modules, so it is the server folder's (wall 6).
//
// A `fero.opt.ts` file is read as data and never run (opt-file.ts; V5-116).
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { rule } from '../client/src/rule.ts'
import { crc32 } from '../client/src/codec/crc.ts'
import { FeroError, refused } from '../client/src/error.ts'
import { READING, memoryOf, sizeText } from '../client/src/opening.ts'
import type { Settings } from './line.ts'
import { readOpt } from './opt-file.ts'

/** Where the layers come from: the process's own, or a test's. */
export interface Sources {
  /** The flags: the words after the script's name. */
  readonly argv: readonly string[]
  readonly env: Readonly<Record<string, string | undefined>>
  /** The working folder, where the look for the nearest package.json starts; null for none. */
  readonly cwd: string | null
  /** The home folder; null for none. */
  readonly home: string | null
  /** A file's text, null when there is no such file; it throws when the file cannot be read, or is not a regular file. */
  readonly read: (file: string) => string | null
  /** A folder's one true path, its links followed. */
  readonly real: (folder: string) => string
}

/** The process's own sources. */
const processSources = (): Sources => {
  let cwd: string | null
  try { cwd = process.cwd() } catch { cwd = null }
  let home: string | null
  try { home = os.homedir() || null } catch { home = null }
  return { argv: process.argv.slice(2), env: process.env, cwd, home, read: fileText, real: fs.realpathSync.native }
}

/**
 * The process's file reader: a regular file's text, or null when there is no such file. It
 * opens the file without waiting and checks its kind before it reads, so a FIFO is never read
 * (a read of one waits for a writer forever), and it throws when the file cannot be opened or
 * is not a regular file (a folder, a FIFO, a device).
 */
export const fileText = (file: string): string | null => {
  let fd: number
  try {
    fd = fs.openSync(file, fs.constants.O_RDONLY | (fs.constants.O_NONBLOCK ?? 0))
  } catch (e) {
    const code = (e as { code?: unknown }).code
    if (code === 'ENOENT' || code === 'ENOTDIR') return null
    throw e
  }
  try {
    if (!fs.fstatSync(fd).isFile()) throw new Error('it is not a regular file')
    return fs.readFileSync(fd, 'utf8')
  } finally {
    fs.closeSync(fd)
  }
}

/** The run this process is in, and the project it is of: the one its last server took in its folder (folder.ts). */
let taken: { readonly project: string, readonly run: string } | undefined
export const joinRun = (project: string, run: string): void => { taken = { project, run } }
/** A server set by hand runs as `project`: it is in no run, unless it started beside a client that is. */
export const leaveRun = (project: string): void => { if (taken !== undefined && project !== inRun(taken.project, taken.run)) taken = undefined }
export const runTaken = (): string | undefined => taken?.run

let seam: Sources | null = null

/**
 * The sources' seam, for a test alone: what it gives takes the place of the process's sources,
 * under a test world too, until sourcesSeam(null). No product code calls it.
 */
export const sourcesSeam = (s: Sources | null): void => { seam = s }

/** The sources an entry reads: the seam's, none (the call alone) under a world, else the process's. */
const sourcesFor = (world: boolean): Sources | null => seam ?? (world ? null : processSources())

// ── The keys (5.7's table) ──────────────────────────────────────────────────────────────────

/** The layers: f a flag, c the call, e a variable, p a file (the project's or the home folder's). */
interface Row {
  readonly layers: string
  /** Whether a name rung may carry it. */
  readonly rung: boolean
  /** Why the other layers may not. */
  readonly why: string
}

const ROWS: Readonly<Record<string, Row>> = Object.assign(Object.create(null) as Record<string, Row>, {
  project: { layers: 'fcep', rung: false, why: 'this process runs with one project, whatever it opens' },
  run: { layers: 'fe', rung: false, why: 'it tells one start of a project from another, so whoever starts it says it' },
  hosts: { layers: 'fcep', rung: true, why: '' },
  me: { layers: 'fce', rung: false, why: 'a file read by every server of a machine would give each the same place' },
  dir: { layers: 'fcep', rung: false, why: 'this process runs with one dir, whatever it opens' },
  server: { layers: 'fcep', rung: true, why: '' },
  rendezvous: { layers: 'fcep', rung: false, why: 'this process links to one directory, whatever it opens' },
  memory: { layers: 'fcep', rung: false, why: 'it is what this process may use, whatever it opens' },
  listen: { layers: 'c', rung: false, why: 'in this build it is the open\'s mark of a server with no socket' },
  copies: { layers: 'c', rung: false, why: 'the other layers come with the founding that reads them' },
  standbys: { layers: 'c', rung: false, why: 'the other layers come with the founding that reads them' },
  methods: { layers: 'c', rung: false, why: 'it is code' },
  'deliver.wait.ms': { layers: 'fcep', rung: false, why: 'this process\'s link threads carry every resource it serves' },
  'link.threads': { layers: 'fcep', rung: false, why: 'this process\'s link threads carry every resource it serves' },
  'spin.us': { layers: 'fcep', rung: false, why: 'this process\'s kernel threads serve every resource it serves' },
  'write.grant': { layers: 'fcep', rung: false, why: 'this process\'s kernel threads serve every resource it serves' },
  // A client's reading keys, by the resource's name too (spec/READS.md pick 15).
  ...Object.fromEntries(READING.map((r) => [`${r.key}.${r.word}`, { layers: 'fcep', rung: true, why: '' }])),
})
const KEYS = Object.keys(ROWS)
const isKey = (k: string): boolean => Object.hasOwn(ROWS, k)
/** Each key's first word: a key of several words is spelled word by word (5.7 pick 3). */
const FIRST_WORDS: ReadonlySet<string> = new Set(KEYS.map((k) => k.split('.')[0] ?? k))

/**
 * A name's rung: the name lowercased, when it is letters and digits alone and no key's first word;
 * else null, and only the global rung is read for it.
 */
export const rungOf = (name: unknown): string | null => {
  if (typeof name !== 'string') return null
  const k = name.toLowerCase()
  return /^[a-z0-9]+$/.test(k) && !FIRST_WORDS.has(k) ? k : null
}

// ── Reading the layers ──────────────────────────────────────────────────────────────────────

type Layer = 'flag' | 'env' | 'project' | 'home'
const CODE: Readonly<Record<Layer | 'call', string>> = { flag: 'f', call: 'c', env: 'e', project: 'p', home: 'p' }

/** One value a layer holds: its name as lowercase words, the value, and how it is written there. */
interface Entry { readonly words: readonly string[], readonly value: unknown, readonly said: string }

/** The four layers but the call, each read; and the nearest package.json. */
type Read = Readonly<Record<Layer, readonly Entry[]>> & { readonly own: Home | null }

/**
 * The variables that are not config (5.7 pick 10), by their exact names: the switches tests,
 * tools and test builds read (the world's, the type check's, the gates', a test build's, and
 * each one the shell's test binaries and the timed runs read). Each is passed over as a key, but
 * at the open of the resource its first word names, where it is that resource's rung. T5 reads
 * the switches' names out of `crates/` and `perf/`.
 */
export const NOT_CONFIG: ReadonlySet<string> = new Set([
  'FERO_ADDON', 'FERO_SOLO', 'FERO_WASM', 'FERO_GUARD', 'FERO_TYPES', 'FERO_SPEC_DIR', 'FERO_SLOTS',
  'FERO_BARE_ASKS', 'FERO_BARE_CORES', 'FERO_BARE_DIALS', 'FERO_BARE_EARLY', 'FERO_BARE_FAULT', 'FERO_BARE_FAULT_HUB', 'FERO_BARE_FLUSH_MS',
  'FERO_BARE_FREE', 'FERO_BARE_LEAD', 'FERO_BARE_LISTEN', 'FERO_BARE_METER', 'FERO_BARE_MORE', 'FERO_BARE_PANIC',
  'FERO_BARE_PANIC_KERNEL', 'FERO_BARE_TAPE', 'FERO_BARE_THREADS', 'FERO_BARE_TLS',
  'FERO_PINS_DIALS', 'FERO_PINS_LEAD', 'FERO_PINS_REPORT', 'FERO_PINS_SPLIT', 'FERO_PINS_STEPS', 'FERO_PINS_THREADS',
])

const config = (resource: string, detail: string, hint: string): FeroError => refused('config', resource, { detail, hint })

/**
 * The flags: `--fero.<path>=<value>`, `--fero.<path> <value>` or a bare `--fero.<path>` (true);
 * none after `--`. The prefix and the words are read lowercased, as a variable's are
 * (`--FERO.dir` is `--fero.dir`), and a flag given again makes its value a list of each value
 * given (V4-10), which `hosts` flattens and every other key refuses as a bad value.
 */
const readFlags = (argv: readonly string[]): Entry[] => {
  const out: Entry[] = []
  const at = new Map<string, number>()
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i] ?? ''
    if (a === '--') break
    const m = /^--fero(?:\.([^=]*))?(?:=([\s\S]*))?$/i.exec(a)
    if (m === null) continue
    const words = m[1] === undefined ? [] : m[1].toLowerCase().split('.')
    const said = m[2] === undefined ? a : a.slice(0, a.indexOf('='))
    let value: unknown
    if (m[2] !== undefined) value = m[2]
    else if (!(argv[i + 1] ?? '-').startsWith('-')) value = argv[++i]
    else value = true
    const key = words.join('.')
    const k = at.get(key)
    const was = k === undefined ? undefined : out[k]
    if (k === undefined || was === undefined) {
      at.set(key, out.length)
      out.push({ words, value, said })
    } else {
      out[k] = { ...was, value: [...(Array.isArray(was.value) ? was.value : [was.value]), value] }
    }
  }
  return out
}

/**
 * The variables: `FERO_<WORDS>`, read lowercased and split at `_`, but the reader's switch and
 * those that are not config, unless `rung` is such a variable's first word.
 */
const readEnv = (env: Readonly<Record<string, string | undefined>>, rung: string | null): Entry[] => {
  const out: Entry[] = []
  for (const k of Object.keys(env).sort()) {
    if (!k.startsWith('FERO_') || k === SWITCH) continue
    const v = env[k]
    if (v === undefined) continue
    const words = k.slice(5).toLowerCase().split('_').filter((w) => w !== '')
    if (NOT_CONFIG.has(k) && (rung === null || words.length < 2 || words[0] !== rung)) continue
    out.push({ words, value: v, said: k })
  }
  return out
}

/** Why a read threw, in words. */
const why = (e: unknown): string => (e instanceof Error ? e.message : String(e))

/** The folder of the nearest package.json at or above the working folder, which is the project. */
interface Home {
  readonly folder: string
  /** Its package.json's text. */
  readonly text: string
  /** Its project's name, `project`'s default. */
  readonly project: () => string
}

/** That folder, null for none, or `config` naming a package.json that is there but cannot be read. */
const homeOf = (s: Sources, resource: string): Home | null | FeroError => {
  if (s.cwd === null) return null
  let folder = path.resolve(s.cwd)
  for (;;) {
    const marker = path.join(folder, 'package.json')
    let text: string | null
    try {
      text = s.read(marker)
    } catch (e) {
      return config(resource, `the package.json at ${marker}, where the project's fero.opt.ts is looked for, could not be read: ${why(e)}`, 'Make the package.json a readable file, or take it away.')
    }
    if (text !== null) return { folder, text, project: () => projectOf(s, folder) }
    const up = path.dirname(folder)
    if (up === folder) return null
    folder = up
  }
}

/** A JSON file's text as an object, empty when it is none. */
export const jsonOf = (text: string | null): Readonly<Record<string, unknown>> => {
  let o: unknown
  try { o = JSON.parse(text ?? '') } catch { o = null }
  return isPlain(o) ? o : {}
}

/** A folder's name as a project's or a package's: lowercase letters, digits and dashes. */
export const slug = (folder: string): string =>
  path.basename(folder).toLowerCase().replace(/[^a-z0-9]+/g, '-').slice(0, 40).replace(/^-+|-+$/g, '') || 'app'

/** A run's name: it is also its folder's. */
export const RUN_NAME = /^\w[\w.-]*$/

/** Where a folder keeps the project its rows were made under: `project`, and the `folder` it was then. */
export const KEEPS = path.join('.fero', 'project.json')

/**
 * A folder's project: its name and 8 characters of its path, so that no two folders share one.
 * A folder that moved keeps the project its rows have. One that was copied does not: the folder
 * it was copied from is still there.
 */
const projectOf = (s: Sources, folder: string): string => {
  const at = s.real(folder)
  const kept = (f: string): Readonly<Record<string, unknown>> => {
    try { return jsonOf(s.read(path.join(f, KEEPS))) } catch { return {} }
  }
  const { project, folder: was } = kept(folder)
  if (typeof project === 'string' && /^[a-z0-9-]+$/.test(project) && typeof was === 'string' && (was === at || kept(was)['project'] !== project)) return project
  return `${slug(at)}-${crc32(Buffer.from(at)).toString(16).padStart(8, '0')}`
}

/**
 * A file's values, as entries: each leaf of its object, arrays being leaves. Its keys are read
 * lowercased at every depth, as a flag's and a variable's are (V4-10), a dotted one word by word
 * as a flag's is, and named as written; gives the two spellings instead when one object holds
 * two keys that lowercase the same, or two leaves spell one name.
 */
const fileEntries = (o: Readonly<Record<string, unknown>>, where: string): Entry[] | { twice: string } => {
  const out: Entry[] = []
  const leaves = new Map<string, string>()
  const walk = (node: Readonly<Record<string, unknown>>, at: readonly string[], written: readonly string[]): string | null => {
    const seen = new Map<string, string>()
    for (const k of Object.keys(node)) {
      const low = k.toLowerCase()
      const had = seen.get(low)
      if (had !== undefined) return `${[...written, had].join('.')} and ${[...written, k].join('.')}`
      seen.set(low, k)
      const v = node[k]
      const words = [...at, ...low.split('.')]
      const name = [...written, k].join('.')
      if (isPlain(v)) {
        const twice = walk(v, words, [...written, k])
        if (twice !== null) return twice
      } else {
        const was = leaves.get(words.join('.'))
        if (was !== undefined) return `${was} and ${name}`
        leaves.set(words.join('.'), name)
        out.push({ words, value: v, said: `${where} at ${name}` })
      }
    }
    return null
  }
  const twice = walk(o, [], [])
  return twice === null ? out : { twice }
}

/** One file read: its entries, none when it is not there, or a FeroError naming it. */
const readFile = (s: Sources, file: string | null, words: string, resource: string): Entry[] | FeroError => {
  if (file === null) return []
  const where = `${words} fero.opt.ts (${file})`
  let text: string | null
  try {
    text = s.read(file)
  } catch (e) {
    return config(resource, `${where} could not be read: ${why(e)}`, 'Make the file a readable file, or take it away.')
  }
  if (text === null) return []
  const got = readOpt(text)
  if ('line' in got) {
    return config(resource, `${where} is not data at line ${got.line}: ${got.what}`, 'Write the file as export default { key: value }, with plain values only: fero reads it as data and never runs it.')
  }
  const entries = fileEntries(got.value, where)
  if (!Array.isArray(entries)) {
    return config(resource, `${where} holds one key twice, as ${entries.twice}: a file's keys are read lowercased, as a flag's and a variable's are`, 'Give each key once, in lowercase.')
  }
  return entries
}

/** Every layer but the call, read for `resource`, whose name rung is `rung`. */
const readLayers = (s: Sources, resource: string, rung: string | null): Read | FeroError => {
  const flag = readFlags(s.argv)
  const own = homeOf(s, resource)
  if (own instanceof FeroError) return own
  const projectAt = own === null ? null : path.join(own.folder, 'fero.opt.ts')
  const project = readFile(s, projectAt, 'the project\'s', resource)
  if (project instanceof FeroError) return project
  const homeAt = s.home === null ? null : path.join(path.resolve(s.home), 'fero.opt.ts')
  const home = homeAt === projectAt ? [] : readFile(s, homeAt, 'the home folder\'s', resource)
  if (home instanceof FeroError) return home
  return { flag, env: readEnv(s.env, rung), project, home, own }
}

// ── Judging the layers (pick 6) ─────────────────────────────────────────────────────────────

/** A plain object: an object whose prototype is Object.prototype or null. */
const isPlain = (v: unknown): v is Readonly<Record<string, unknown>> =>
  typeof v === 'object' && v !== null && !Array.isArray(v) && (Object.getPrototypeOf(v) === Object.prototype || Object.getPrototypeOf(v) === null)

/** The layers a key may come from, in words. */
const carriers = (row: Row): string => {
  const parts = [...(row.layers.includes('f') ? ['a flag'] : []), ...(row.layers.includes('c') ? ['the call'] : []), ...(row.layers.includes('e') ? ['a variable'] : []), ...(row.layers.includes('p') ? ['a fero.opt.ts file'] : [])]
  const last = parts.pop() ?? ''
  return parts.length === 0 ? last : `${parts.join(', ')} or ${last}`
}

/** How far apart two words are, by single edits. */
const distance = (a: string, b: string): number => {
  const prev = Array.from({ length: b.length + 1 }, (_, j) => j)
  for (let i = 1; i <= a.length; i++) {
    let diag = prev[0] ?? 0
    prev[0] = i
    for (let j = 1; j <= b.length; j++) {
      const t = prev[j] ?? 0
      prev[j] = Math.min(t + 1, (prev[j - 1] ?? 0) + 1, diag + (a[i - 1] === b[j - 1] ? 0 : 1))
      diag = t
    }
  }
  return prev[b.length] ?? 0
}

/** The word of `known` nearest an unknown one, within two edits and fewer than its letters, or null. */
export const nearest = (word: string, known: readonly string[]): string | null => {
  let best: string | null = null
  let d = Math.min(3, word.length)
  for (const k of known) {
    const e = distance(word, k)
    if (e < d) { d = e; best = k }
  }
  return best
}

const unknown = (resource: string, e: Entry, word: string): FeroError => {
  const near = nearest(word, KEYS)
  return config(resource, `the unknown option ${e.said}`, `Leave it out: fero reads no option of that name${near === null ? '' : `; did you mean ${near}?`}`)
}

/**
 * The walk (`config-cascade.2`): each entry of each layer is a key on the global rung, a key on
 * this resource's rung, or another name's rung, which is that resource's to judge. Gives the
 * first refusal, or null.
 */
const judge = (read: Read, rung: string | null, resource: string): FeroError | null => {
  for (const layer of ['flag', 'env', 'project', 'home'] as const) {
    for (const e of read[layer]) {
      const p = e.words
      const first = p[0] ?? ''
      const second = p[1] ?? ''
      // No name, or a name with an empty word (`--fero..dir`), is no key's.
      if (p.length === 0 || p.includes('')) return unknown(resource, e, '')
      if (FIRST_WORDS.has(first)) {
        const k = spelled(p, 0, resource, e)
        if (k instanceof FeroError) return k
        const bad = layerOf(k, layer, null, e, resource)
        if (bad !== null) return bad
        continue
      }
      if (p.length === 1) return unknown(resource, e, first)
      // Another name's rung: not this entry's to judge.
      if (first !== rung) continue
      if (!FIRST_WORDS.has(second)) return unknown(resource, e, second)
      const k = spelled(p, 1, resource, e)
      if (k instanceof FeroError) return k
      const bad = layerOf(k, layer, rung, e, resource)
      if (bad !== null) return bad
    }
  }
  return null
}

/** The key the words from `at` spell, all of them: the key, or why they spell none. */
const spelled = (p: readonly string[], at: number, resource: string, e: Entry): string | FeroError => {
  const rest = p.slice(at)
  if (isKey(rest.join('.'))) return rest.join('.')
  for (let n = rest.length - 1; n > 0; n--) {
    const k = rest.slice(0, n).join('.')
    if (isKey(k)) return longer(resource, e, k)
  }
  return unknown(resource, e, rest.join('.'))
}

/** A name under a key, which takes a value. */
const longer = (resource: string, e: Entry, key: string): FeroError =>
  config(resource, `${e.said}, a longer name under the key ${key}`, `${key} takes a value, not a group: set ${key} itself.`)

/** A key's row; every caller has checked it is a key. */
const rowOf = (key: string): Row => ROWS[key] as Row

/** Whether `key` may come from `layer` on its rung: null, or the refusal. */
const layerOf = (key: string, layer: Layer, rung: string | null, e: Entry, resource: string): FeroError | null => {
  const row = rowOf(key)
  if (!row.layers.includes(CODE[layer])) return config(resource, `${key} from ${e.said}, a layer that may not carry it`, `Set ${key} in ${carriers(row)} only: ${row.why}.`)
  if (rung !== null && !row.rung) return config(resource, `${key} from ${e.said}, a name's rung`, `Set ${key} on the global rung, with no name: ${row.why}.`)
  return null
}

// ── Taking a key (pick 2) ───────────────────────────────────────────────────────────────────

/** A key's value and where it came from. */
interface Found {
  readonly value: unknown
  readonly said: string
  /** The layer: a flag's and a variable's text are read in the text forms; a file's and the call's are what they are. */
  readonly from: 'flag' | 'call' | 'env' | 'file'
}

/** Whether a layer's value is no value: an empty text, or a list of hosts with no name in it. */
const empty = (key: string, v: unknown): boolean =>
  typeof v === 'string' && (key === 'hosts' ? v.split(',').every((x) => x.trim() === '') : v.trim() === '')

/**
 * Every rung that holds `key`, first to last: the flag, the call, the variable, the project's
 * file, the home folder's, and inside each but the call this resource's name rung first; last,
 * `project`'s default.
 */
const holders = (read: Read | null, call: Readonly<Record<string, unknown>>, key: string, rung: string | null): Found[] => {
  const out: Found[] = []
  const on = (layer: Layer): void => {
    if (read === null) return
    for (const name of rung === null || !rowOf(key).rung ? [null] : [rung, null]) {
      const e = read[layer].find((x) => (name === null ? x.words.join('.') === key : x.words[0] === name && x.words.slice(1).join('.') === key))
      if (e !== undefined && !empty(key, e.value)) out.push({ value: e.value, said: e.said, from: layer === 'flag' || layer === 'env' ? layer : 'file' })
    }
  }
  on('flag')
  const given = inCall(call, key)
  if (given !== undefined) out.push({ value: given, said: 'the call', from: 'call' })
  on('env')
  on('project')
  on('home')
  if (key === 'project' && out.length === 0 && read !== null && read.own !== null) out.push({ value: read.own.project(), said: 'this folder', from: 'file' })
  return out
}

/** `key`'s value in a call: a key of several words as objects, one in each (5.7 pick 3), or dotted. */
const inCall = (call: Readonly<Record<string, unknown>>, key: string): unknown => {
  if (Object.hasOwn(call, key)) return call[key]
  let at: unknown = call
  for (const w of key.split('.')) at = isPlain(at) && Object.hasOwn(at, w) ? at[w] : undefined
  return at
}

/** The first rung that holds `key`, which gives its value. */
const take = (read: Read | null, call: Readonly<Record<string, unknown>>, key: string, rung: string | null): Found | undefined =>
  holders(read, call, key, rung)[0]

/** A value shown in a message. */
const show = (v: unknown): string => {
  const s = typeof v === 'string' ? JSON.stringify(v) : Array.isArray(v) ? JSON.stringify(v) ?? String(v) : String(v)
  return s.length > 64 ? `${s.slice(0, 61)}...` : s
}

/** Whether `s` is `ip:port`, an IPv6 address in brackets. */
const isIpPort = (s: string): boolean => {
  const [, v4, v6, port] = /^(?:(\d{1,3}(?:\.\d{1,3}){3})|(\[[0-9A-Fa-f:.]+\])):(\d{1,5})$/.exec(s) ?? []
  return Number(port) <= 65_535 && (v4 === undefined ? URL.canParse(`http://${v6}`) : v4.split('.').every((n) => Number(n) <= 255 && String(Number(n)) === n))
}

/** A key's value checked against its row (pick 7): the value, or why it is bad. */
const valueOf = (key: string, f: Found): { ok: unknown } | { why: string } => {
  const v = typeof f.value === 'string' && f.from !== 'call' ? f.value.trim() : f.value
  // The text forms (`true`, `1`, digits, a list at commas) are a flag's and a variable's alone,
  // which can carry nothing but text: a file's and the call's values are what they are (5.7
  // pick 7).
  const text = f.from === 'flag' || f.from === 'env'
  // A flag given more than once gives a list: `hosts` takes it, every other key one value.
  if (f.from === 'flag' && Array.isArray(v) && key !== 'hosts') return { why: `a flag given more than once gives a list, and ${key} takes one value` }
  const reading = READING.find((r) => `${r.key}.${r.word}` === key)
  if (reading !== undefined) {
    const n = reading.read(v, text)
    return typeof n === 'number' ? { ok: n } : { why: n }
  }
  switch (key) {
    case 'project':
    case 'dir':
      return typeof v === 'string' && v !== '' ? { ok: v } : { why: 'it must be text, not empty' }
    case 'run':
      return typeof v === 'string' && RUN_NAME.test(v) ? { ok: v } : { why: 'it must be letters, digits, dots and dashes' }
    case 'rendezvous':
      return typeof v === 'string' && isIpPort(v) ? { ok: v } : { why: 'it must be one address, ip:port' }
    case 'hosts': {
      if (typeof v === 'string' && f.from === 'file') return { why: 'in a file it must be a list of addresses, as text only in a flag or a variable' }
      const split = (x: unknown): unknown[] => (typeof x === 'string' ? x.split(',').map((y) => y.trim()).filter((y) => y !== '') : [x])
      const list = typeof v === 'string' && text ? split(v) : Array.isArray(v) && f.from === 'flag' ? v.flatMap(split) : v
      if (!Array.isArray(list) || list.length === 0) return { why: 'it must be a list of addresses, not empty' }
      if (!list.every((x) => typeof x === 'string' && x !== '')) return { why: 'each address must be text, not empty' }
      return { ok: Object.freeze([...list as string[]]) }
    }
    case 'me':
      if (typeof v === 'string' && text && /^\d+$/.test(v) && Number.isSafeInteger(Number(v))) return { ok: Number(v) }
      return Number.isSafeInteger(v) && (v as number) >= 0 ? { ok: v } : { why: 'it must be a whole number, 0 or more' }
    case 'deliver.wait.ms':
    case 'spin.us': {
      const n = typeof v === 'string' && text && /^\d{1,4}$/.test(v) ? Number(v) : v
      return Number.isSafeInteger(n) && (n as number) >= 0 && (n as number) <= 1000 ? { ok: n } : { why: `it must be a whole number of ${key === 'spin.us' ? 'microseconds' : 'milliseconds'} from 0 to 1000` }
    }
    case 'link.threads': {
      const n = typeof v === 'string' && text && /^\d$/.test(v) ? Number(v) : v
      return n === 1 || n === 2 || n === 4 ? { ok: n } : { why: 'it must be 1, 2 or 4' }
    }
    case 'write.grant': {
      const n = typeof v === 'string' && text && /^\d{1,3}$/.test(v) ? Number(v) : v
      return Number.isSafeInteger(n) && (n as number) >= 1 && (n as number) <= 512 ? { ok: n } : { why: 'it must be a whole number of writes from 1 to 512' }
    }
    case 'memory': {
      const n = memoryOf(v)
      return typeof n === 'number' ? { ok: n } : { why: n }
    }
    case 'server':
      if (v === true || (text && (v === 'true' || v === '1'))) return { ok: true }
      if (v === false || (text && (v === 'false' || v === '0'))) return { ok: false }
      return { why: f.from === 'file' && typeof v === 'string' ? 'in a file it must be true or false, not text' : 'it must be true or false' }
    default:
      return { ok: v }
  }
}

/** `key`'s value from `f`, checked (`config-cascade.2`; off, the value as it came), or the refusal. */
const checked = (key: string, f: Found, resource: string): unknown => {
  const r = rule('config-cascade.2', () => valueOf(key, f), { ok: f.value })
  if ('ok' in r) return r.ok
  return config(resource, `${key} ${show(f.value)} from ${f.said}: ${r.why}`, `Give ${key} as ${HOW[key] ?? 'its row says'}.`)
}

const HOW: Readonly<Record<string, string>> = {
  project: 'the project\'s name',
  run: 'the run\'s name',
  dir: 'the folder this server keeps its data in',
  hosts: 'the cluster\'s addresses, host:port each, as a list (in a flag or a variable, split by commas)',
  me: 'this server\'s place in hosts, from 0',
  server: 'true or false',
  rendezvous: 'the box\'s directory address, ip:port',
  memory: 'the most this process may use, a size such as \'2GB\', at least 128MB',
  'deliver.wait.ms': 'how long a busy client link holds its deliveries, in whole milliseconds: 0 for none, at most 1000',
  'link.threads': 'the threads that carry this server\'s sockets: 1, 2 or 4',
  'spin.us': 'how long a kernel thread spins before it parks, in whole microseconds: 0 for none, at most 1000',
  'write.grant': 'the most writes a group grants a client at a time, from 1 to 512',
  'linger.ms': 'how long a selection with no link stays subscribed, in whole milliseconds: 0 for none, at most 60000',
  'connect.wait': 'how long an open looks before it says who is missing: a Duration from 100 ms to 10 minutes',
}

/** Nothing gave a project, a folder included. */
const noProject = (read: Read | null, resource: string): FeroError => (read === null
  ? config(resource, 'no project', `Give project in the call: ${SWITCH}=off reads nothing else.`)
  : config(resource, 'no project, and no package.json here or above', 'Start in your project\'s folder, or give project in the call, --fero.project or FERO_PROJECT.'))

/** The reader's own switch (V4-10): `off` is the call alone, `on` or nothing the layers. */
const SWITCH = 'FERO_CONFIG'

/**
 * Every layer read and judged, or the call alone (`config-cascade.1` off, no sources, or
 * `FERO_CONFIG=off`, under which no flag, variable but the switch, or file is read).
 */
const layers = (s: Sources | null, rung: string | null, resource: string): Read | null | FeroError =>
  rule('config-cascade.1', () => {
    if (s === null) return null
    const said = s.env[SWITCH]
    const mode = (said ?? '').trim().toLowerCase()
    if (mode === 'off') return null
    if (mode !== '' && mode !== 'on') {
      const bad = rule('config-cascade.2', () => config(resource, `${SWITCH} ${show(said)}: it is off (the call alone), on, or unset`, `Set ${SWITCH}=off to read the call alone, or leave it out.`), null)
      if (bad !== null) return bad
    }
    const read = readLayers(s, resource, rung)
    if (read instanceof FeroError) return read
    const bad = rule('config-cascade.2', () => judge(read, rung, resource), null)
    return bad ?? read
  }, null)

// ── The opens ───────────────────────────────────────────────────────────────────────────────

/** The keys that tune a server ("When a number is a key"): the line hands each to the addon by its name. */
export const TUNING = ['deliver.wait.ms', 'link.threads', 'spin.us', 'write.grant'] as const

/** The keys this process's server is started with, which any server's open may give (pick 9). */
export const PROCESS_KEYS: readonly string[] = ['project', 'hosts', 'me', 'dir', 'rendezvous', 'memory', ...TUNING]

/** What a server starts with when nothing set its `hosts`, `me` or `dir`: the folder that gives them (pick 18; folder.ts). */
export interface FolderSettings extends Omit<Settings, 'hosts' | 'me' | 'dir'> {
  /** The project's folder, its true path, and the project its rows are of. */
  readonly home: { readonly folder: string, readonly project: string }
  /** The run this process is in already; undefined for the folder's next. */
  readonly run: string | undefined
}

/** The three keys that say where a server lives: set together, or not at all (pick 18). */
const PLACE = ['hosts', 'me', 'dir'] as const

/** What a server started by this open runs with, read and checked. */
const settingsOf = (s: Sources | null, read: Read | null, call: Readonly<Record<string, unknown>>, resource: string, running?: string): Settings | FolderSettings | FeroError => {
  const got: Record<string, unknown> = {}
  const from: Record<string, string> = {}
  for (const key of [...PLACE, 'rendezvous', 'memory', ...TUNING]) {
    const f = take(read, call, key, null)
    if (f === undefined) continue
    const v = checked(key, f, resource)
    if (v instanceof FeroError) return v
    got[key] = v
    from[key] = f.said
  }
  const none = PLACE.filter((k) => from[k] === undefined)
  if (none.length > 0) {
    if (none.length < PLACE.length) return config(resource, `no ${none.join(' and no ')}, beside ${PLACE.filter((k) => !none.includes(k)).map((k) => `${k} from ${from[k]}`).join(' and ')}`, 'Give hosts, me and dir, all three; or none of them, and the server is its folder\'s own.')
    if (s === null || read === null) return config(resource, 'no hosts, no me and no dir', `Give all three in the call: ${SWITCH}=off reads nothing else.`)
    if (read.own === null) return config(resource, 'no hosts, me or dir, and no package.json here or above', 'Start the server in your project\'s folder, or give it all three.')
    const project = named('project', read, call, resource) as string | FeroError
    if (project instanceof FeroError) return project
    const run = named('run', read, {}, resource) as string | undefined | FeroError
    if (run instanceof FeroError) return run
    // A process whose client runs already is in that client's run.
    const at = running === undefined ? { project, run: run ?? takenOf(project) } : outOfRun(running, run)
    return { ...got, ...at, home: { folder: s.real(read.own.folder), project: read.own.project() } }
  }
  const project = running ?? projectOn(read, call, resource) ?? noProject(read, resource)
  if (project instanceof FeroError) return project
  const hosts = got['hosts'] as readonly string[]
  const me = got['me'] as number
  if (Array.isArray(hosts) && Number.isSafeInteger(me) && me >= hosts.length) {
    const bad = rule('config-cascade.2', () => config(resource, `me ${me} from ${from['me']}: it must be a place among the ${hosts.length} of hosts`, 'Give me as this server\'s place in hosts, from 0.'), null)
    if (bad !== null) return bad
  }
  return { project, ...got } as unknown as Settings
}

/**
 * The first name a call gives that is none of `keys`, or undefined: a key of several words is
 * looked for under its words' objects, or dotted (5.7 pick 3).
 */
export const outside = (call: Readonly<Record<string, unknown>>, keys: readonly string[]): string | undefined => {
  const walk = (node: Readonly<Record<string, unknown>>, at: readonly string[]): string | undefined => {
    for (const k of Object.keys(node)) {
      if (node[k] === undefined) continue
      const name = [...at, ...k.split('.')].join('.')
      if (keys.includes(name)) continue
      const v = node[k]
      if (isPlain(v) && keys.some((x) => x.startsWith(`${name}.`))) {
        const bad = walk(v, name.split('.'))
        if (bad !== undefined) return bad
        continue
      }
      return name
    }
    return undefined
  }
  return walk(call, [])
}

/** A key's value, checked, or undefined when no layer holds it. */
const named = (key: string, read: Read | null, call: Readonly<Record<string, unknown>>, resource: string): unknown => {
  const f = take(read, call, key, null)
  return f === undefined ? undefined : checked(key, f, resource)
}

/** The run of `project` this process took. */
const takenOf = (project: string): string | undefined => (taken?.project === project ? taken.run : undefined)

/**
 * The project a process runs with: `project`, and its `run` after an `@`, so that a run beside
 * the first meets it nowhere (cli/DESIGN.md 2.2). With no run named it is the one `took` gives.
 * Undefined when no layer names a project.
 */
const projectOn = (read: Read | null, call: Readonly<Record<string, unknown>>, resource: string, took?: typeof takenOf): string | undefined | FeroError => {
  const project = named('project', read, call, resource) as string | undefined | FeroError
  if (project === undefined || project instanceof FeroError) return project
  const run = named('run', read, {}, resource) as string | undefined | FeroError
  return run instanceof FeroError ? run : inRun(project, run ?? took?.(project))
}

/** The variable that names a run, for a hint. */
export const RUN_VAR = 'FERO_RUN'

/** The variables of a program that is to join the run `run`: this process's, and that name. */
export const joining = (run: string): Readonly<Record<string, string | undefined>> => ({ ...process.env, [RUN_VAR]: run })

/** The script this process was started with. */
export const script = (): string => process.argv[1] ?? ''

/** The first run of a folder. */
export const FIRST = '1'

/** A project's name in one of its runs: in the first it is the project's own. */
export const inRun = (project: string, run: string = FIRST): string => (run === FIRST ? project : `${project}@${run}`)

/** `inRun` the other way: the project and the run of a client's name, `run` being the one that is named. */
const outOfRun = (whole: string, run?: string): { readonly project: string, readonly run: string } => {
  if (run === undefined && taken !== undefined && whole === inRun(taken.project, taken.run)) return taken
  return run === undefined || run === FIRST ? { project: whole, run: FIRST } : { project: whole.slice(0, -run.length - 1), run }
}

/** The run a project's whole name is of. */
export const runOf = (whole: string): string => /@([^@]*)$/.exec(whole)?.[1] ?? FIRST

/** What the command line reads of the config (cli/DESIGN.md 2.2, 2.5). */
export interface CommandConfig {
  /** The project, without its run. */
  readonly project?: string
  readonly run?: string
  readonly hosts?: readonly string[]
  readonly rendezvous?: string
  /** The folder of the nearest package.json, null for none: its true path, its own project's name, and package.json's `main`. */
  readonly home: { readonly folder: string, readonly project: string, readonly main: string | null } | null
}

/** The file a package.json's text names as its `main`, or null. */
export const mainIn = (text: string | null): string | null => {
  const { main } = jsonOf(text)
  return typeof main === 'string' && main.trim() !== '' ? main.trim() : null
}

/** The process keys a command needs, each read and checked when a layer holds it. */
export const commandConfig = (sources?: Sources): CommandConfig | FeroError => {
  const s = sources ?? sourcesFor(false)
  const read = layers(s, null, '')
  if (read instanceof FeroError) return read
  const got: Record<string, unknown> = { home: null }
  if (s !== null && read !== null && read.own !== null) {
    got['home'] = { folder: s.real(read.own.folder), project: read.own.project(), main: mainIn(read.own.text) }
  }
  for (const key of ['project', 'run', 'hosts', 'rendezvous']) {
    const v = named(key, read, {}, '')
    if (v instanceof FeroError) return v
    if (v !== undefined) got[key] = v
  }
  return got as unknown as CommandConfig
}

/** What the cascade gives an open (pick 8): each part is read when it is asked for. */
export interface OpenConfig {
  /** `server` from a flag, a variable or a file; undefined when the call gives it, or nothing. */
  readonly server: boolean | undefined
  /** Where `server` came from, as it is written there, when a layer but the call gave it. */
  readonly from: string | undefined
  /**
   * Where a client looks, from a flag, a variable or a file: `hosts`, or with none anywhere
   * `rendezvous`, or with neither `own`, the directory of this process's server; undefined when
   * the call gives it, or nothing.
   */
  seeds(own?: string): { readonly hosts: readonly string[] } | { readonly rendezvous: string } | undefined | FeroError
  /** Those of the process's `keys` the call gives, each as the layers settle it (pick 9). */
  given(keys: readonly string[]): Given | FeroError
  /**
   * A client's reading keys from a flag, a variable or a file, the name rung first, as the open
   * passes them on (spec/READS.md pick 15); the call's own the client reads, so none is here.
   */
  keys(): { readonly linger?: { readonly ms: number }, readonly connect?: { readonly wait: number } } | FeroError
  /** The project of a client this open starts. */
  project(): string | FeroError
  /** What the process of a client this open starts may use, in bytes; null with none said. */
  memory(): number | null | FeroError
  /** What a server this open starts runs with; its project is `running`, this process's client's, when there is one. */
  settings(running?: string): Settings | FolderSettings | FeroError
}

/** The words of the client pin's refusals (V4-10): `server: false` keeps a resource a client. */
export const PIN_HINT = 'server: false keeps a resource a client from any layer: drop one of the two.'

/** Whether a rung's `server` reads `false`: the call's as it is, another layer's as its row reads it. */
const readsFalse = (f: Found): boolean => {
  if (f.from === 'call') return f.value === false
  const r = valueOf('server', f)
  return 'ok' in r && r.ok === false
}

/** An open's keys from the layers: `world` says a test world is on, and then the call is read alone. */
export const openConfig = (name: unknown, call: Readonly<Record<string, unknown>>, world: boolean, sources?: Sources): OpenConfig | FeroError => {
  const resource = typeof name === 'string' ? name : String(name)
  const rung = rungOf(name)
  const s = sources ?? sourcesFor(world)
  const read = layers(s, rung, resource)
  if (read instanceof FeroError) return read
  const all = read === null ? [] : holders(read, call, 'server', rung)
  const top = all[0]
  const said = top === undefined || top.from === 'call' ? undefined : top
  const server = said === undefined ? top?.value : checked('server', said, resource)
  if (server instanceof FeroError) return server
  // The client pin is sticky (V4-10): `server: true` over a `false` that any rung of this
  // resource holds is refused, naming both. Off, the higher rung's true is read, as the order says.
  if (server === true) {
    const pin = rule('config-cascade.2', () => all.find((f) => f !== top && readsFalse(f)), undefined)
    if (pin !== undefined) return config(resource, `server true from ${top?.said}, while server false from ${pin.said} keeps it a client`, PIN_HINT)
  }
  return {
    server: said === undefined ? undefined : server as boolean,
    from: said?.said,
    seeds: (own) => {
      const hosts = take(read, call, 'hosts', rung)
      const [key, f] = hosts === undefined ? ['rendezvous', take(read, call, 'rendezvous', null)] as const : ['hosts', hosts] as const
      if (f?.from === 'call') return undefined
      const v = f === undefined ? own : checked(key, f, resource)
      if (v === undefined) return undefined
      return v instanceof FeroError ? v : { [key]: v } as { hosts: readonly string[] } | { rendezvous: string }
    },
    given: (keys) => {
      const out: Record<string, unknown> = {}
      for (const key of keys) {
        if (inCall(call, key) === undefined) continue
        const v = key === 'project' ? projectOn(read, call, resource, takenOf) : named(key, read, call, resource)
        if (v instanceof FeroError) return v
        out[key] = v
      }
      return out
    },
    keys: () => {
      const out: Record<string, unknown> = {}
      for (const { key, word } of READING) {
        const f = take(read, call, `${key}.${word}`, rung)
        if (f === undefined || f.from === 'call') continue
        const v = checked(`${key}.${word}`, f, resource)
        if (v instanceof FeroError) return v
        out[key] = { [word]: v }
      }
      return out
    },
    project: () => projectOn(read, call, resource, takenOf) ?? noProject(read, resource),
    memory: () => (named('memory', read, call, resource) ?? null) as number | null | FeroError,
    settings: (running) => settingsOf(s, read, call, resource, running),
  }
}

/** The file a variable names; undefined for none. */
const fileNamed = (by: string, sources?: Sources): string | undefined => {
  const v = (sources ?? seam ?? processSources()).env[by]
  return v === undefined || v === '' ? undefined : v
}

/** The addon's file a variable names (`FERO_ADDON`, SHELL 2.13), for server/line.ts. */
export const addonNamed = (sources?: Sources): string | undefined => fileNamed('FERO_ADDON', sources)

/** A test world's module a variable names (`FERO_SOLO`, WORLD.md 5), for server/test-world/core.ts. */
export const moduleNamed = (sources?: Sources): string | undefined => fileNamed('FERO_SOLO', sources)

/**
 * Whether the app is in development, for the line of `link-ends.6`, which only prints
 * (V5-108).
 */
export const developing = (sources?: Sources): boolean => (sources ?? seam ?? processSources()).env['NODE_ENV'] !== 'production'

// ── The process's keys (`config-cascade.3`) ─────────────────────────────────────────────────

/** Keys of the process's, as a call gives them or a server runs with them. */
export type Given = Readonly<Record<string, unknown>>

/** What this process runs with now: its server's settings, and its client's project and `memory`, each null for none. */
export interface Runs { readonly server: Given | null, readonly client: Given | null }

const same = (a: unknown, b: unknown): boolean =>
  Array.isArray(a) && Array.isArray(b) ? a.length === b.length && a.every((v, i) => v === b[i]) : Object.is(a, b)

/**
 * The first key of `given` unlike what this process runs with, refused `config`
 * (`config-cascade.3`; off, none is compared), or null.
 */
export const unlike = (given: Given, runs: Runs, resource: string): FeroError | null =>
  rule('config-cascade.3', () => {
    for (const key of Object.keys(given)) {
      const say = key === 'memory' ? (v: unknown): string => sizeText(v as number) : show
      for (const has of [runs.server, runs.client !== null && Object.hasOwn(runs.client, key) ? runs.client : null]) {
        if (has === null || same(given[key], has[key])) continue
        return config(resource, `${key} ${say(given[key])}, while this process runs with ${has[key] == null ? `no ${key}` : `${key} ${say(has[key])}`}`, `This process runs with one ${key}: give that one, or leave ${key} out.`)
      }
    }
    return null
  }, null)
