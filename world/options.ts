// The world runner's command line, read (run.ts has its words).

import { readFileSync } from 'node:fs'
import path from 'node:path'
import type { Still } from './app.ts'
import { type ConfigName, type Threads, CONFIGS, DEFAULT_THREADS, ROOT, SEEDED, THREADS } from './wasm.ts'

/** The plants' seeds unless `--seeds` says. */
const PLANT_SEEDS = 20
/** A command the runner cannot run. */
export class Usage extends Error {}
export interface Options {
  configs: ConfigName[]
  from: number
  to: number
  shard: { i: number, n: number } | null
  clients: 'typescript' | 'rust'
  readers: boolean
  /** `--owed`: a shared root's servers give the answers `io` owes (spec/DISK.md 5.1). */
  owed: boolean
  /** How a server's groups sit on its kernel threads. */
  threads: Threads
  plant: ConfigName | null
  /** Where each seed's history goes, or null. */
  history: string | null
  /** RULE_OFF, read: the id and which halves it switches off. */
  off: { id: string, rust: boolean, ts: boolean } | null
  /** The tapes' digest spacing (null: they record nothing), `--again`, `--keep`'s folder, `--digests`. */
  every: number | null, again: boolean, keep: string | null, digests: boolean
  /** `--reach`: a count of 5.3 at 0 fails the run. */
  reach: boolean
  /** What `still` writes, and which servers' lives listen through `data` (the recorder's page 5.4). */
  still: Still & { listen: 'none' | 'early' | 'late' }
}
/** RULE_OFF=<id>[:rust|:ts], read; the id, or what stands before the `/` of one place of a rule, must be the ledger's. */
export const readOff = (value: string | undefined, ids: ReadonlySet<string>): Options['off'] => {
  if (value === undefined || value === '') return null
  const half = value.endsWith(':rust') ? 'rust' : value.endsWith(':ts') ? 'ts' : 'both'
  const id = half === 'both' ? value : value.slice(0, value.lastIndexOf(':'))
  if (!ids.has(id.replace(/\/.*$/, ''))) throw new Usage(`RULE_OFF names ${id}, which spec/ledger.json does not hold`)
  return { id, rust: half !== 'ts', ts: half !== 'rust' }
}
/** The ledger's rule ids. */
export const ledgerIds = (): Set<string> => {
  const rules = JSON.parse(readFileSync(path.join(ROOT, 'spec', 'ledger.json'), 'utf8')) as { id: string }[]
  return new Set(rules.map((r) => r.id))
}
/** The command's options, read; a Usage when they do not read. */
export const readArgs = (argv: readonly string[], env: Readonly<Record<string, string | undefined>>): Options => {
  const o: Options = { configs: [...SEEDED], from: 1, to: 20, shard: null, clients: 'typescript', readers: false, owed: false, threads: DEFAULT_THREADS, plant: null, history: null, off: null, every: 1, again: false, keep: null, digests: false, reach: false, still: { sets: 10_000, rows: 100, bytes: 100, listen: 'none' } }
  let seeds = false
  const config = (s: string | undefined): ConfigName => {
    if (!(CONFIGS as readonly string[]).includes(s ?? '')) throw new Usage(`no configuration ${s ?? ''}; there are ${CONFIGS.join(', ')}`)
    return s as ConfigName
  }
  for (let k = 0; k < argv.length; k++) {
    const a = argv[k], v = argv[k + 1]
    switch (a) {
      case '--config':
        o.configs = (v ?? '').split(',').map(config)
        k++
        break
      case '--seeds': {
        const m = /^(\d+)\.\.(\d+)$/.exec(v ?? '')
        if (m === null || Number(m[1]) > Number(m[2]) || !Number.isSafeInteger(Number(m[2]))) throw new Usage('--seeds is a..b, a at most b')
        o.from = Number(m[1])
        o.to = Number(m[2])
        seeds = true
        k++
        break
      }
      case '--shard': {
        const m = /^(\d+)\/(\d+)$/.exec(v ?? '')
        if (m === null || Number(m[1]) >= Number(m[2])) throw new Usage('--shard is i/n, i below n')
        o.shard = { i: Number(m[1]), n: Number(m[2]) }
        k++
        break
      }
      case '--clients':
        if (v !== 'typescript' && v !== 'rust') throw new Usage('--clients is typescript or rust')
        o.clients = v
        k++
        break
      case '--threads':
        if (!(THREADS as readonly string[]).includes(v ?? '')) throw new Usage(`--threads is ${THREADS.join(' or ')}`)
        o.threads = v as Threads
        k++
        break
      case '--readers':
        o.readers = true
        break
      case '--owed':
        o.owed = true
        break
      case '--reach':
        o.reach = true
        break
      case '--plant':
        o.plant = config(v)
        k++
        break
      case '--every':
        if (v === 'off') o.every = null
        else if (/^[1-9]\d{0,8}$/.test(v ?? '')) o.every = Number(v)
        else throw new Usage('--every is a number above 0, or off')
        k++
        break
      case '--keep':
        if (v === undefined || v === '') throw new Usage('--keep names a folder')
        o.keep = path.resolve(v)
        k++
        break
      case '--again':
      case '--digests':
        o[a === '--again' ? 'again' : 'digests'] = true
        break
      case '--sets':
      case '--rows':
      case '--bytes': {
        const n = /^[1-9]\d{0,8}$/.test(v ?? '') ? Number(v) : 0
        if (n === 0) throw new Usage(`${a} is a number above 0`)
        o.still = { ...o.still, [a.slice(2)]: n }
        k++
        break
      }
      case '--listen':
        if (v !== 'none' && v !== 'early' && v !== 'late') throw new Usage('--listen is none, early or late')
        o.still = { ...o.still, listen: v }
        k++
        break
      case '--history':
        if (v === undefined || v === '') throw new Usage('--history names a folder')
        o.history = v
        k++
        break
      default:
        throw new Usage(`no option ${a ?? ''}`)
    }
  }
  o.off = readOff(env['RULE_OFF'], ledgerIds())
  if (o.off !== null && o.plant === null) throw new Usage('RULE_OFF goes with --plant: a plant never runs as a green gate 16')
  if (o.plant !== null && o.off === null) throw new Usage('--plant needs RULE_OFF=<id>[:rust|:ts]')
  if (o.again && o.plant !== null) throw new Usage('--again goes not with --plant: a plant\'s same-bytes is the seed then the seed again')
  if (o.every === null && (o.again || o.keep !== null || o.digests)) throw new Usage('--again, --keep and --digests read the tapes, which --every off leaves empty')
  if (o.history !== null && o.clients === 'rust') throw new Usage('--history goes with the TypeScript clients: the Rust stand-in makes no history')
  if (o.plant !== null) {
    o.configs = [o.plant]
    if (!seeds) { o.from = 1; o.to = PLANT_SEEDS }
  }
  return o
}
