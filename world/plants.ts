// The client's planted mistakes in the world (client DESIGN 5.4; 2.18, C9a's pick 3): each of its
// 4.2's ids that has a seeded catch, switched off on its side, through the runner's `--plant`, on
// its configurations in turn until one is red (`methods` alone for a call's ids, else `base`, then
// `churn`, then `solo`), seeds 1 to 20 each. A catch counts as the runner counts it: red on a seed
// that is green with every rule on, by any check; the reading names the check, and 4.2's beside
// it. The bar, fixed before the first run: at least 39 of 4.2's 62 sites caught by a seed.
//
//   node world/plants.ts [<id>...]
//       one line an id, then `ok plants: <n> of 62 sites caught by a seed, bar 39`, or `FAIL
//       plants: ...`; with ids, those alone and no bar. Two runners at a time.
import { spawn } from 'node:child_process'
import path from 'node:path'
import { ROOT, modulePath } from './wasm.ts'

/** A site: its id, the side its off form switches, 4.2's catch, and the reach count (5.5, pick 4) it waits on, if any. */
interface Site { id: string, side: 'ts' | 'rust' | 'both', catch: string, reach?: string }

const ts = (id: string, c: string, reach?: string): Site => ({ id, side: 'ts', catch: c, ...(reach === undefined ? {} : { reach }) })
const rust = (id: string, c: string, reach?: string): Site => ({ id, side: 'rust', catch: c, ...(reach === undefined ? {} : { reach }) })

/** 4.2's ids with a seeded catch; `presence-rows.1` (M-lease) since C9b (client DESIGN 2.20 pick 4). */
export const SITES: readonly Site[] = [
  ts('write-surface.2', 'CL2'), ts('subscribe.25', 'M-ryw'), ts('write-surface.13', 'CL1'), ts('error-shape.1', 'M-inside'),
  ts('client-sessions.1', 'F-02'), ts('client-sessions.2', 'F-02'), ts('client-sessions.7', 'M-finish'),
  ts('stream-numbers.1', 'F-02'), ts('stream-numbers.2', 'M-finish'), ts('stream-numbers.3', 'M-finish'),
  ts('stream-numbers.6', 'M-order'), ts('stream-numbers.9', 'F-02'),
  ts('methods.1', 'CL7'), ts('stream-numbers.14', 'F-02'), ts('route-smart.1', 'M-finish'), ts('route-smart.2', 'M-inside'),
  ts('positions.2', 'M-mono'), ts('open.6', 'M-finish'), ts('world.1', 'world'),
  ts('selection.1', 'M-cover'), ts('selection.4', 'CL3'), ts('selection.5', 'M-cover', 'c'), ts('selection.2', 'F-04'), ts('selection.3', 'F-04'),
  ts('subscribe.11', 'M-rows'), ts('subscribe.13', 'CL3'), ts('subscribe.14', 'F-04'), ts('subscribe.16', 'CL3'),
  ts('subscribe.18', 'M-finish', 'b'), ts('subscribe.20', 'M-finish', 'b'), ts('hold.1', 'CL3'),
  ts('subscribe.15', 'F-04'), ts('commit-object.1', 'CL3'), ts('commit-object.2', 'total'), ts('fold-all.1', 'M-rows'), ts('connect.3', 'CL3'),
  ts('get.2', 'CL6'), ts('presence-rows.1', 'M-lease'),
  rust('subscribe.1', 'F-04', 'a'), rust('subscribe.2', 'F-04', 'a'), rust('subscribe.4', 'F-04', 'a'), rust('subscribe.5', 'F-04', 'a'),
  rust('subscribe.7', 'M-finish', 'a'), rust('positions.1', 'CL3'), rust('subscribe.6', 'M-flow'), rust('subscribe.32', 'CL4'), rust('subscribe.31', 'CL5'),
  { id: 'subscribe.37', side: 'both', catch: 'M-cover', reach: 'd' }, { id: 'subscribe.41', side: 'both', catch: 'M-time' },
]

/** 4.2's sites with an off form, and the bar: 5.4's sure seeded reading. */
const SITES_ALL = 62
const BAR = 39

/** A call's ids run on `methods` alone, and the lease's renew on `lapse` first (C9b's pick 4). */
export const configsOf = (id: string): string[] => {
  if (id === 'methods.1' || id === 'stream-numbers.14') return ['methods']
  if (id === 'presence-rows.1') return ['lapse', 'base', 'churn']
  return ['base', 'churn', 'solo']
}

interface Got { config: string | null, line: string, reached: string }

/** One plant through the runner: its last stdout line and the TypeScript marker's reach line. */
const runOne = (wasm: string, s: Site, config: string): Promise<{ ok: boolean, line: string, reached: string }> => new Promise((resolve) => {
  const off = s.side === 'both' ? s.id : `${s.id}:${s.side}`
  const p = spawn(process.execPath, ['--experimental-strip-types', path.join(ROOT, 'world/run.ts'), '--plant', config, '--seeds', '1..20'], {
    env: { ...process.env, FERO_WASM: wasm, RULE_OFF: off }, stdio: ['ignore', 'pipe', 'pipe'],
  })
  let out = ''
  let err = ''
  p.stdout.on('data', (b: Buffer) => { out += b.toString() })
  p.stderr.on('data', (b: Buffer) => { err += b.toString() })
  p.on('close', (code) => {
    const line = out.trim().split('\n').at(-1) ?? ''
    const reached = /its TypeScript marker was reached (\d+) times/.exec(err)?.[1] ?? '-'
    resolve({ ok: code === 0 && line.startsWith('ok plant '), line: line === '' ? `exit ${code}: ${err.trim().split('\n').at(-1) ?? ''}` : line, reached })
  })
})

const plantOne = async (wasm: string, s: Site): Promise<Got> => {
  let last = { line: '', reached: '-' }
  for (const config of configsOf(s.id)) {
    const r = await runOne(wasm, s, config)
    if (r.ok) return { config, line: r.line, reached: r.reached }
    // A seed red with every rule on is no reading: it stops the plant.
    if (/is red with every rule on|^exit /.test(r.line)) return { config: null, line: r.line, reached: r.reached }
    last = r
  }
  return { config: null, line: last.line, reached: last.reached }
}

/** The check that went red: a monitor's name, or the red text's first words. */
const checkOf = (line: string): string => /monitor: ([^:]+):/.exec(line)?.[1] ?? line.replace(/^ok plant [^:]+: red on \S+ seed \d+, /, '').slice(0, 40)

const main = async (argv: readonly string[]): Promise<number> => {
  const only = argv.length === 0 ? null : new Set(argv)
  const sites = SITES.filter((s) => only === null || only.has(s.id))
  if (only !== null && sites.length !== only.size) {
    process.stderr.write(`world/plants.ts: no seeded site ${[...only].filter((id) => !SITES.some((s) => s.id === id)).join(', ')}\n`)
    return 2
  }
  const wasm = modulePath()
  const got = new Map<string, Got>()
  let next = 0
  const worker = async (): Promise<void> => {
    while (next < sites.length) {
      const s = sites[next++] as Site
      got.set(s.id, await plantOne(wasm, s))
    }
  }
  await Promise.all([worker(), worker()])
  let caught = 0
  for (const s of sites) {
    const g = got.get(s.id) as Got
    if (g.config !== null) caught++
    const check = g.config === null ? '-' : checkOf(g.line)
    const note = g.config === null ? `green: ${g.line}` : check === s.catch ? '' : `4.2 names ${s.catch}`
    console.log(`plant ${s.id} (${s.side}): ${g.config === null ? 'not caught' : `${g.config}, ${check}`}; marker reached ${g.reached}${s.reach === undefined ? '' : `; reach (${s.reach})`}${note === '' ? '' : `; ${note}`}`)
  }
  if (only !== null) return 0
  const text = `${caught} of ${SITES_ALL} sites caught by a seed, bar ${BAR} (${sites.length} with a seeded catch tried)`
  console.log(caught >= BAR ? `ok plants: ${text}` : `FAIL plants: ${text}`)
  return caught >= BAR ? 0 : 1
}

// Run as a command only: world/tally.ts reads SITES and configsOf.
if (process.argv[1] !== undefined && path.resolve(process.argv[1]) === path.resolve(ROOT, 'world', 'plants.ts')) {
  process.exitCode = await main(process.argv.slice(2))
}
