// The config reader (spec/SURFACE.md 2.9; 5.7, A1's frame): the one file that reads flags,
// `FERO_` variables and `fero.opt.ts` files (`config-cascade.1`).
//
// A key's value comes from the first of six layers that holds it: a flag (`--fero.<key>`), the
// call, a variable (`FERO_<KEY>`), the project's `fero.opt.ts`, the home folder's, then the
// default (API.md 9, v4's order). Inside each layer but the call, this resource's name rung
// (`--fero.orders.server`, `FERO_ORDERS_SERVER`, `{ orders: { server } }`) comes before the
// global one. `FERO_CONFIG=off`, v4's switch (V4-10), makes every entry read its call alone,
// with no flag, other variable or file read. Each key names the layers that may carry it, and a key met in another layer, a
// key no row holds, or a bad value is refused `config`, naming the key and the layer
// (`config-cascade.2`); so is a `server: true` above a `false` that any rung of the resource
// holds, since `server: false` keeps it a client from any layer (V4-10's sticky pin, which
// open.ts also holds against a server's key in the call). A process key unlike one this
// process already runs with is refused `config` too (`config-cascade.3`): this file keeps the
// keys a started server or client runs with.
//
// Three entries read it: `fero.server(opts)` and `fero.connect(project)` through index.ts, and
// `fero(name, opts)` through open.ts, which under a test world gives it the call alone (5.7
// pick 5), so a seed never reads the machine's variables or files. A browser loads the
// client's open alone, which reads its call alone: this file names Node's modules, so it is
// the server folder's (wall 6).
//
// A `fero.opt.ts` file is read as data and never run (pick 4; the owner's, 7.3 item 13): its
// text, comments aside, is `export default` and one object literal of plain values.
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { rule } from '../client/src/rule.ts'
import { FeroError, refused } from '../client/src/error.ts'
import type { Settings } from './line.ts'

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
}

/** What `fero.server` takes. */
export interface ServerOpts {
  readonly project?: string
  readonly hosts?: readonly string[]
  readonly me?: number
  readonly dir?: string
}

/** The process's own sources. */
const processSources = (): Sources => {
  let cwd: string | null
  try { cwd = process.cwd() } catch { cwd = null }
  let home: string | null
  try { home = os.homedir() || null } catch { home = null }
  return { argv: process.argv.slice(2), env: process.env, cwd, home, read: fileText }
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
  hosts: { layers: 'fcep', rung: true, why: '' },
  me: { layers: 'fce', rung: false, why: 'a file read by every server of a machine would give each the same place' },
  dir: { layers: 'fcep', rung: false, why: 'this process runs with one dir, whatever it opens' },
  server: { layers: 'fcep', rung: true, why: '' },
  listen: { layers: 'c', rung: false, why: 'in this build it is the open\'s mark of a server with no socket' },
  copies: { layers: 'c', rung: false, why: 'the other layers come with the founding that reads them' },
  standbys: { layers: 'c', rung: false, why: 'the other layers come with the founding that reads them' },
  methods: { layers: 'c', rung: false, why: 'it is code' },
})
const KEYS = Object.keys(ROWS)
const isKey = (k: string): boolean => Object.hasOwn(ROWS, k)

/**
 * A name's rung: the name lowercased, when it is letters and digits alone and no key's name;
 * else null, and only the global rung is read for it.
 */
export const rungOf = (name: unknown): string | null => {
  if (typeof name !== 'string') return null
  const k = name.toLowerCase()
  return /^[a-z0-9]+$/.test(k) && !isKey(k) ? k : null
}

// ── Reading the layers ──────────────────────────────────────────────────────────────────────

type Layer = 'flag' | 'env' | 'project' | 'home'
const CODE: Readonly<Record<Layer | 'call', string>> = { flag: 'f', call: 'c', env: 'e', project: 'p', home: 'p' }

/** One value a layer holds: its name as lowercase words, the value, and how it is written there. */
interface Entry { readonly words: readonly string[], readonly value: unknown, readonly said: string }

/** The four layers but the call, each read. */
type Read = Readonly<Record<Layer, readonly Entry[]>>

/**
 * The variables that are not config (5.7 pick 10), by their exact names: the switches tests,
 * tools and test builds read (the world's, the type check's, the gates', a test build's, and
 * each one the shell's test binaries and the timed runs read). Each is passed over as a key, but
 * at the open of the resource its first word names, where it is that resource's rung (A1's
 * review, fix 11). T5 reads the switches' names out of `crates/` and `perf/`.
 */
export const NOT_CONFIG: ReadonlySet<string> = new Set([
  'FERO_ADDON', 'FERO_WASM', 'FERO_GUARD', 'FERO_TYPES', 'FERO_SPEC_DIR', 'FERO_SLOTS',
  'FERO_BARE_ASKS', 'FERO_BARE_CORES', 'FERO_BARE_DIALS', 'FERO_BARE_EARLY', 'FERO_BARE_FAULT', 'FERO_BARE_FAULT_HUB', 'FERO_BARE_FLUSH_MS', 'FERO_BARE_HOP',
  'FERO_BARE_LEAD', 'FERO_BARE_LEASE_MS', 'FERO_BARE_LISTEN', 'FERO_BARE_METER', 'FERO_BARE_MORE', 'FERO_BARE_PANIC',
  'FERO_BARE_PANIC_KERNEL', 'FERO_BARE_SPLIT', 'FERO_BARE_TAPE', 'FERO_BARE_THREADS', 'FERO_BARE_TLS', 'FERO_BARE_WAKE_US',
  'FERO_PINS_LEAD', 'FERO_PINS_REPORT', 'FERO_PINS_SPLIT', 'FERO_PINS_THREADS',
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

/**
 * The project's file: `fero.opt.ts` beside the nearest package.json at or above `cwd`, null
 * for none, or `config` naming a package.json that is there but cannot be read.
 */
const projectFile = (s: Sources, resource: string): string | null | FeroError => {
  if (s.cwd === null) return null
  let dir = path.resolve(s.cwd)
  for (;;) {
    const marker = path.join(dir, 'package.json')
    let text: string | null
    try {
      text = s.read(marker)
    } catch (e) {
      return config(resource, `the package.json at ${marker}, where the project's fero.opt.ts is looked for, could not be read: ${why(e)}`, 'Make the package.json a readable file, or take it away.')
    }
    if (text !== null) return path.join(dir, 'fero.opt.ts')
    const up = path.dirname(dir)
    if (up === dir) return null
    dir = up
  }
}

/**
 * A file's values, as entries: each leaf of its object, arrays being leaves. Its keys are read
 * lowercased at every depth, as a flag's and a variable's are (V4-10), and named as written;
 * gives the two spellings instead when one object holds two keys that lowercase the same.
 */
const fileEntries = (o: Readonly<Record<string, unknown>>, where: string): Entry[] | { twice: string } => {
  const out: Entry[] = []
  const walk = (node: Readonly<Record<string, unknown>>, at: readonly string[], written: readonly string[]): string | null => {
    const seen = new Map<string, string>()
    for (const k of Object.keys(node)) {
      const low = k.toLowerCase()
      const had = seen.get(low)
      if (had !== undefined) return `${[...written, had].join('.')} and ${[...written, k].join('.')}`
      seen.set(low, k)
      const v = node[k]
      if (isPlain(v)) {
        const twice = walk(v, [...at, low], [...written, k])
        if (twice !== null) return twice
      } else {
        out.push({ words: [...at, low], value: v, said: `${where} at ${[...written, k].join('.')}` })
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
  const projectAt = projectFile(s, resource)
  if (projectAt instanceof FeroError) return projectAt
  const project = readFile(s, projectAt, 'the project\'s', resource)
  if (project instanceof FeroError) return project
  const homeAt = s.home === null ? null : path.join(path.resolve(s.home), 'fero.opt.ts')
  const home = homeAt === projectAt ? [] : readFile(s, homeAt, 'the home folder\'s', resource)
  if (home instanceof FeroError) return home
  return { flag, env: readEnv(s.env, rung), project, home }
}

// ── Judging the layers (pick 6) ─────────────────────────────────────────────────────────────

/** A plain object: an object whose prototype is Object.prototype or null. */
const isPlain = (v: unknown): v is Readonly<Record<string, unknown>> =>
  typeof v === 'object' && v !== null && !Array.isArray(v) && (Object.getPrototypeOf(v) === Object.prototype || Object.getPrototypeOf(v) === null)

/** The layers a key may come from, in words. */
const carriers = (row: Row): string => {
  const parts = [...(row.layers.includes('f') ? ['a flag'] : []), 'the call', ...(row.layers.includes('e') ? ['a variable'] : []), ...(row.layers.includes('p') ? ['a fero.opt.ts file'] : [])]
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

/** The key nearest an unknown word, within two edits and fewer than its letters, or null. */
const nearest = (word: string): string | null => {
  let best: string | null = null
  let d = Math.min(3, word.length)
  for (const k of KEYS) {
    const e = distance(word, k)
    if (e < d) { d = e; best = k }
  }
  return best
}

const unknown = (resource: string, e: Entry, word: string): FeroError => {
  const near = nearest(word)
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
      if (isKey(first)) {
        if (p.length > 1) return longer(resource, e, first)
        const bad = layerOf(first, layer, null, e, resource)
        if (bad !== null) return bad
        continue
      }
      if (p.length === 1) return unknown(resource, e, first)
      // Another name's rung: not this entry's to judge.
      if (first !== rung) continue
      if (!isKey(second)) return unknown(resource, e, second)
      if (p.length > 2) return longer(resource, e, second)
      const bad = layerOf(second, layer, rung, e, resource)
      if (bad !== null) return bad
    }
  }
  return null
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
 * file, the home folder's, and inside each but the call this resource's name rung first.
 */
const holders = (read: Read | null, call: Readonly<Record<string, unknown>>, key: string, rung: string | null): Found[] => {
  const out: Found[] = []
  const on = (layer: Layer): void => {
    if (read === null) return
    for (const name of rung === null || !rowOf(key).rung ? [null] : [rung, null]) {
      const e = read[layer].find((x) => (name === null ? x.words.length === 1 && x.words[0] === key : x.words.length === 2 && x.words[0] === name && x.words[1] === key))
      if (e !== undefined && !empty(key, e.value)) out.push({ value: e.value, said: e.said, from: layer === 'flag' || layer === 'env' ? layer : 'file' })
    }
  }
  on('flag')
  if (Object.hasOwn(call, key) && call[key] !== undefined) out.push({ value: call[key], said: 'the call', from: 'call' })
  on('env')
  on('project')
  on('home')
  return out
}

/** The first rung that holds `key`, which gives its value. */
const take = (read: Read | null, call: Readonly<Record<string, unknown>>, key: string, rung: string | null): Found | undefined =>
  holders(read, call, key, rung)[0]

/** A value shown in a message. */
const show = (v: unknown): string => {
  const s = typeof v === 'string' ? JSON.stringify(v) : Array.isArray(v) ? JSON.stringify(v) ?? String(v) : String(v)
  return s.length > 64 ? `${s.slice(0, 61)}...` : s
}

/** A key's value checked against its row (pick 7): the value, or why it is bad. */
const valueOf = (key: string, f: Found): { ok: unknown } | { why: string } => {
  const v = typeof f.value === 'string' && f.from !== 'call' ? f.value.trim() : f.value
  // The text forms (`true`, `1`, digits, a list at commas) are a flag's and a variable's alone,
  // which can carry nothing but text: a file's and the call's values are what they are (the
  // frame's table; since A1's review, fix 8).
  const text = f.from === 'flag' || f.from === 'env'
  // A flag given more than once gives a list: `hosts` takes it, every other key one value.
  if (f.from === 'flag' && Array.isArray(v) && key !== 'hosts') return { why: `a flag given more than once gives a list, and ${key} takes one value` }
  switch (key) {
    case 'project':
    case 'dir':
      return typeof v === 'string' && v !== '' ? { ok: v } : { why: 'it must be text, not empty' }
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
  dir: 'the folder this server keeps its data in',
  hosts: 'the cluster\'s addresses, host:port each, as a list (in a flag or a variable, split by commas)',
  me: 'this server\'s place in hosts, from 0',
  server: 'true or false',
}

/** A key no layer gave: where it may come from. */
const missing = (key: string, resource: string): FeroError =>
  config(resource, `no ${key}`, `Give ${key} in ${carriers(rowOf(key))}: --fero.${key}, FERO_${key.toUpperCase()}.`)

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

// ── The entries ─────────────────────────────────────────────────────────────────────────────

/** `fero.server(opts)`'s settings (5.7 pick 8): project, hosts, me and dir, read and checked. */
export const serverSettings = (opts: unknown, sources?: Sources): Settings | FeroError => {
  if (opts !== undefined && !isPlain(opts)) return config('', 'options that are not an object', 'Give fero.server an object: { project, hosts, me, dir }.')
  const call = (opts ?? {}) as Readonly<Record<string, unknown>>
  // The call of fero.server takes its four keys alone.
  const extra = rule('config-cascade.2', () => Object.keys(call).find((k) => call[k] !== undefined && !['project', 'hosts', 'me', 'dir'].includes(k)), undefined)
  if (extra !== undefined) return config('', `the option ${extra} on fero.server`, 'Give fero.server project, hosts, me and dir alone.')
  const read = layers(sources ?? sourcesFor(false), null, '')
  if (read instanceof FeroError) return read
  const got: Record<string, unknown> = {}
  const from: Record<string, string> = {}
  for (const key of ['project', 'hosts', 'me', 'dir']) {
    const f = take(read, call, key, null)
    if (f === undefined) return missing(key, '')
    const v = checked(key, f, '')
    if (v instanceof FeroError) return v
    got[key] = v
    from[key] = f.said
  }
  const hosts = got['hosts'] as readonly string[]
  const me = got['me'] as number
  if (Array.isArray(hosts) && Number.isSafeInteger(me) && me >= hosts.length) {
    const bad = rule('config-cascade.2', () => config('', `me ${me} from ${from['me']}: it must be a place among the ${hosts.length} of hosts`, 'Give me as this server\'s place in hosts, from 0.'), null)
    if (bad !== null) return bad
  }
  return { project: got['project'] as string, hosts, me, dir: got['dir'] as string }
}

/** `fero.connect(project)`'s project, read and checked. */
export const connectProject = (project: unknown, sources?: Sources): string | FeroError => {
  const read = layers(sources ?? sourcesFor(false), null, '')
  if (read instanceof FeroError) return read
  const f = take(read, project === undefined ? {} : { project }, 'project', null)
  if (f === undefined) return missing('project', '')
  const v = checked('project', f, '')
  return v instanceof FeroError ? v : v as string
}

/** What the cascade gives an open (5.7 pick 8): `server`, and a client's seeds, each when a layer but the call gave it. */
export interface OpenConfig {
  /** `server` from a flag, a variable or a file; undefined when the call gives it, or nothing. */
  readonly server: boolean | undefined
  /** Where `server` came from, as it is written there, when a layer but the call gave it. */
  readonly from: string | undefined
  /** A client's `hosts` from a flag, a variable or a file; undefined when the call gives them, or nothing. */
  seeds(): readonly string[] | undefined | FeroError
}

const CALL_ALONE: OpenConfig = { server: undefined, from: undefined, seeds: () => undefined }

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
  const read = layers(sources ?? sourcesFor(world), rung, resource)
  if (read instanceof FeroError) return read
  if (read === null) return CALL_ALONE
  const one = (key: string): unknown => {
    const f = take(read, call, key, rung)
    return f === undefined || f.from === 'call' ? undefined : checked(key, f, resource)
  }
  const all = holders(read, call, 'server', rung)
  const top = all[0]
  const server = top === undefined ? undefined : top.from === 'call' ? top.value : checked('server', top, resource)
  if (server instanceof FeroError) return server
  // The client pin is sticky (V4-10): `server: true` over a `false` that any rung of this
  // resource holds is refused, naming both. Off, the higher rung's true is read, as the order says.
  if (server === true) {
    const pin = rule('config-cascade.2', () => all.find((f) => f !== top && readsFalse(f)), undefined)
    if (pin !== undefined) return config(resource, `server true from ${top?.said}, while server false from ${pin.said} keeps it a client`, PIN_HINT)
  }
  if (top === undefined || top.from === 'call') return { server: undefined, from: undefined, seeds: () => one('hosts') as readonly string[] | undefined | FeroError }
  return { server: server as boolean, from: top.said, seeds: () => one('hosts') as readonly string[] | undefined | FeroError }
}

/** The addon's file a variable names (`FERO_ADDON`, SHELL 2.13 pick 10), for server/line.ts; undefined for none. */
export const addonNamed = (sources?: Sources): string | undefined => {
  const v = (sources ?? seam ?? processSources()).env['FERO_ADDON']
  return v === undefined || v === '' ? undefined : v
}

// ── The process's keys (`config-cascade.3`, pick 9) ─────────────────────────────────────────

/** The keys this process runs with. */
interface Keys { readonly project?: string, readonly hosts?: readonly string[], readonly me?: number, readonly dir?: string, readonly listen?: boolean }

/** One entry's keys, kept: whether its start or link still lives, and what was kept before it. */
interface Held { readonly keys: Keys, live: boolean, readonly before: Held | null }

/** What `keepServer` and `keepClient` give back: `drop()`, at a start that rejected, a stop or a close. */
export interface Kept { drop(): void }

/** The server's keys and the client's, each the latest kept that lives. */
const slots: { server: Held | null, client: Held | null } = { server: null, client: null }

/**
 * Keeps `keys` in `slot` from now, before the start or link is made, so another entry in the
 * same tick meets them (`config-cascade.3`). Its drop puts back the latest entry kept before
 * it that still lives: a start that rejects "already started" leaves the running server's keys.
 */
const keep = (slot: 'server' | 'client', keys: Keys): Kept => {
  const mine: Held = { keys, live: true, before: slots[slot] }
  slots[slot] = mine
  return {
    drop: () => {
      mine.live = false
      if (slots[slot] !== mine) return
      let e = mine.before
      while (e !== null && !e.live) e = e.before
      slots[slot] = e
    },
  }
}

/** A server about to start with `s`: its keys are kept until the drop. */
export const keepServer = (s: Settings): Kept => keep('server', { project: s.project, hosts: [...s.hosts], me: s.me, dir: s.dir, listen: true })

/** A client about to link to `project`: its key is kept until the drop. */
export const keepClient = (project: string): Kept => keep('client', { project })

const same = (a: unknown, b: unknown): boolean => {
  const x = typeof a === 'string' && Array.isArray(b) ? [a] : a
  return Array.isArray(x) && Array.isArray(b) ? x.length === b.length && x.every((v, i) => v === b[i]) : Object.is(x, b)
}

/** The process keys an entry or an open gives. */
export type Given = Readonly<Partial<Record<'project' | 'hosts' | 'me' | 'dir' | 'listen', unknown>>>

/**
 * The first process key in `given` unlike one this process runs with, refused `config`
 * (`config-cascade.3`; off, none is compared), or null.
 */
export const unlike = (given: Given, resource: string): FeroError | null =>
  rule('config-cascade.3', () => {
    for (const key of ['project', 'hosts', 'me', 'dir', 'listen'] as const) {
      if (!Object.hasOwn(given, key) || given[key] === undefined) continue
      for (const runs of [slots.server, slots.client]) {
        const has = runs?.keys[key]
        if (has === undefined || same(given[key], has)) continue
        return config(resource, `${key} ${show(given[key])}, while this process runs with ${key} ${show(has)}`, `This process runs with one ${key}: give that one, or leave ${key} out.`)
      }
    }
    return null
  }, null)

// ── A fero.opt.ts file read as data (pick 4) ────────────────────────────────────────────────

/**
 * Reads a `fero.opt.ts` file's text as data: `export default`, one object literal of plain
 * values (texts in either quote, numbers, true, false, null, arrays and objects, keys as names
 * or quoted, a comma after the last item), then an optional `;`, comments anywhere between.
 * Gives the object, or the line of the first thing that is not data and what it is. What it
 * takes is also a module that exports the same object (pick 4): so a carriage return inside a
 * text, `\0` before a digit and a key `__proto__` are refused (A1's review, fix 12).
 */
export const readOpt = (text: string): { value: Record<string, unknown> } | { line: number, what: string } => {
  let i = 0
  class Stop extends Error {
    readonly what: string
    readonly at: number
    constructor(what: string, at: number) {
      super(what)
      this.what = what
      this.at = at
    }
  }
  const fail = (what: string, at = i): never => { throw new Stop(what, at) }
  const skip = (): void => {
    for (;;) {
      while (i < text.length && /\s/.test(text[i] ?? '')) i++
      if (text.startsWith('//', i)) {
        while (i < text.length && text[i] !== '\n') i++
      } else if (text.startsWith('/*', i)) {
        const end = text.indexOf('*/', i + 2)
        if (end < 0) fail('a comment that does not end')
        i = end + 2
      } else return
    }
  }
  const word = (): string => {
    const m = /^[A-Za-z_$][\w$]*/.exec(text.slice(i, i + 256))
    return m === null ? '' : m[0]
  }
  const ESC: Readonly<Record<string, string>> = { n: '\n', t: '\t', r: '\r', b: '\b', f: '\f', v: '\v', 0: '\0', '\\': '\\', '\'': '\'', '"': '"', '/': '/' }
  const str = (): string => {
    const q = text[i++]
    let out = ''
    for (;;) {
      // A module ends a text at a line's end, a carriage return's too.
      if (i >= text.length || text[i] === '\n' || text[i] === '\r') fail('a text that does not end on its line')
      const c = text[i++]
      if (c === q) return out
      if (c !== '\\') { out += c; continue }
      const e = text[i++]
      // A module is strict, and refuses `\0` before a digit (an old octal escape).
      if (e === '0' && /[0-9]/.test(text[i] ?? '')) fail('an escape \\0 followed by a digit, which a module refuses', i - 2)
      if (e === 'u') {
        const h = text.slice(i, i + 4)
        if (!/^[0-9a-fA-F]{4}$/.test(h)) fail('an escape that is not \\uXXXX', i - 2)
        out += String.fromCharCode(parseInt(h, 16))
        i += 4
      } else if (e !== undefined && Object.hasOwn(ESC, e)) out += ESC[e]
      else fail('an escape that is not data', i - 2)
    }
  }
  const value = (depth: number): unknown => {
    if (depth > 64) fail('values nested too deep')
    skip()
    const c = text[i]
    if (c === '{') return obj(depth)
    if (c === '[') {
      i++
      const out: unknown[] = []
      for (;;) {
        skip()
        if (text[i] === ']') { i++; return out }
        out.push(value(depth + 1))
        skip()
        if (text[i] === ',') { i++; continue }
        if (text[i] === ']') { i++; return out }
        fail('an array whose items are not split by commas')
      }
    }
    if (c === '"' || c === '\'') return str()
    if (c === '`') fail('a template text, which may run code')
    const num = /^-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?(?![\w$.])/.exec(text.slice(i, i + 64))
    if (num !== null) { i += num[0].length; return Number(num[0]) }
    const w = word()
    if (w === 'true' || w === 'false' || w === 'null') { i += w.length; return w === 'true' ? true : w === 'false' ? false : null }
    if (text.startsWith('...', i)) fail('a spread, which is code')
    return fail(w === '' ? 'something that is not a value' : `the name ${w}, which is code, not a value`)
  }
  const obj = (depth: number): Record<string, unknown> => {
    i++
    const out: Record<string, unknown> = Object.create(null) as Record<string, unknown>
    for (;;) {
      skip()
      if (text[i] === '}') { i++; return out }
      const at = i
      let key: string
      if (text[i] === '"' || text[i] === '\'') key = str()
      else {
        key = word()
        if (key === '') fail(text.startsWith('...', i) ? 'a spread, which is code' : 'a key that is not a name or a text')
        i += key.length
      }
      // A module reads this key as the object's prototype, not as a key.
      if (key === '__proto__') fail('the key __proto__, which a module reads as the object\'s prototype', at)
      if (Object.hasOwn(out, key)) fail(`the key ${key} twice`, at)
      skip()
      if (text[i] !== ':') fail(`a key, ${key}, with no value after a colon`)
      i++
      out[key] = value(depth + 1)
      skip()
      if (text[i] === ',') { i++; continue }
      if (text[i] === '}') { i++; return out }
      fail('an object whose items are not split by commas')
    }
  }
  try {
    skip()
    if (word() !== 'export') fail('text before export default, or none')
    i += 6
    skip()
    if (word() !== 'default') fail('export with no default')
    i += 7
    skip()
    if (text[i] !== '{') fail('a default that is not one object')
    const got = obj(1)
    skip()
    if (text[i] === ';') i++
    skip()
    if (i < text.length) fail('text after the object')
    return { value: got }
  } catch (e) {
    if (!(e instanceof Stop)) throw e
    return { line: text.slice(0, e.at).split('\n').length, what: e.what }
  }
}
