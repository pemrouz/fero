// The slice's T4 tally (server/DESIGN.md 4.4): every switched id of 4.4's first five rows, on its
// counting page, caught or not. An id's halves are its Rust half (a site under crates/) and its
// TypeScript half (a site in client/ or server/), as rule-scan finds them; an id is caught when
// every half is, and a half is caught by a named test or by a seed.
//   A named test: a TypeScript half's line of tools/bite.mjs reads red; a Rust half's
//   `*_off_bites` test in crates/kernel/tests passes, flow's or io's `tests/plants.rs` passes with
//   the id in its list, or `sim-run kernel-events --off <id>` bites.
//   A seed: `RULE_OFF=<id>:<half> node world/run.ts --plant <config>`, seeds 1 to 20, ends
//   `ok plant` on one of the id's configurations, tried in order; the kernel's by
//   `sim-run lead-plants --option kag-c0`, in its own leader-path world.
// Each run's output is kept in `<out>/`; with `--resume` a file already there is read again in
// place of its run, so a restart loses little. The bars are the page's, fixed before the first run.
//
//   node world/tally.ts [--out <dir>] [--jobs 2] [--tables] [--resume]
//       a line an id, a line a page, then `ok tally: <n> of 138 caught, bar 118, ...` or
//       `FAIL tally: ...`, and the client's sites caught by a seed against its own bar (39 of 62).
//       `--tables` runs no world plant: the named tests and the kernel's lead-plants alone.
import { spawn } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import path from 'node:path'
import { ROOT, modulePath } from './wasm.ts'
import { SITES, configsOf } from './plants.ts'

const range = (stem: string, ns: readonly number[]): string[] => ns.map((n) => `${stem}.${n}`)

/** 4.4's first five rows: each page's ids, and its bar (85 % of its switched ids, rounded up). */
const PAGES: readonly { page: string, ids: readonly string[], switched: number, bar: number }[] = [
  { page: 'kernel', switched: 34, bar: 29, ids: [
    'batch-checksum.1', 'client-sessions.7', ...range('fold-all', [1, 2, 3]), ...range('judged-writes', [1, 4, 6]), 'record-key.1',
    ...range('row-store', [1, 2, 3, 4, 9]), 'row-version.1', ...range('shape-rule', [2, 3]), 'slot-sequence.1', ...range('slot-table', [1, 2]),
    ...range('stream-numbers', [4, 5, 6, 7, 8, 9, 12, 13, 16]), ...range('writer-judging', [1, 2, 3, 4, 5, 7, 9, 10, 11]), 'writer-time.3',
    'raft-leader-transfer.2', 'writer-time.1', 'writer-time.2'] },
  { page: 'server', switched: 26, bar: 23, ids: [
    ...range('client-sessions', [5, 9, 14]), ...range('cluster-version', [1, 4]), 'fold-all.6', ...range('links', [1, 2, 3, 5]), 'main-wake.1',
    ...range('methods', [2, 10]), ...range('open', [1, 2, 6, 8]), ...range('presence-rows', [2, 3]), ...range('route-forward', [1, 2, 3]),
    'slot-table.3', 'spawn.1', 'stream-numbers.15', 'system-resources.1', ...range('world', [1, 2, 5]), 'writer-time.6'] },
  { page: 'client', switched: 56, bar: 48, ids: [
    ...range('client-sessions', [1, 2]), ...range('commit-object', [1, 2]), ...range('connect', [1, 2, 3, 5]), ...range('error-shape', [1, 3]),
    'fault.1', 'fold-all.4', ...range('get', [1, 2]), 'hold.1', ...range('lens', [1, 2, 3]), ...range('link-ends', [1, 4]), 'methods.1',
    ...range('positions', [1, 2]), 'presence-rows.1', ...range('route-smart', [1, 2]), ...range('selection', [1, 2, 3, 4, 5]),
    ...range('stream-numbers', [1, 2, 3, 14]), 'subscribe.*', 'whole-hold.1', ...range('write-surface', [1, 2, 3, 10, 13])] },
  { page: 'deriver', switched: 17, bar: 15, ids: [
    ...range('derive-loop', [1, 2, 3, 4, 5, 6, 7, 8, 9]), ...range('joined-slots', [1, 2]), ...range('srchi-marks', [6, 9, 10, 11, 12, 14])] },
  { page: 'recorder', switched: 5, bar: 5, ids: range('input-recorder', [1, 2, 3, 5, 6]) },
]
const SLICE = { all: 138, bar: 118 }

/** Ids 4.4 counts as switched though no site holds them, with the reason. */
const NO_SITE: Readonly<Record<string, string>> = { 'world.5': 'J12: ctx.now() and ctx.id() are not built (7.2)' }

/**
 * Each id's configurations for a seed: this page's from 4.2, `leader` and `part` read on those
 * that exist; the deriver's from its 4.1, its `base` read as `derive`; the recorder's on `base`.
 * Else the client's `configsOf`, for an id its `SITES` has.
 */
const SEEDED: Readonly<Record<string, readonly string[]>> = {
  'route-forward.1': ['base'], 'route-forward.2': ['base', 'crash', 'methods'], 'route-forward.3': ['methods', 'crash'],
  'client-sessions.14': ['base'], 'slot-table.3': ['base'], 'cluster-version.1': ['base'], 'main-wake.1': ['base'],
  'links.1': ['base'], 'links.2': ['base'], 'links.3': ['base'], 'links.5': ['base'],
  'client-sessions.5': ['lapse'], 'client-sessions.9': ['lapse'], 'presence-rows.2': ['lapse'], 'presence-rows.3': ['lapse', 'base', 'crash'],
  'writer-time.6': ['lapse'], 'methods.2': ['methods'], 'methods.10': ['methods'], 'stream-numbers.15': ['methods'], 'writer-judging.10': ['methods'],
  'open.1': ['base'], 'open.2': ['base'], 'open.6': ['base'], 'open.8': ['solo'], 'world.1': ['base'], 'world.2': ['base'], 'fault.1': ['base --readers'],
  'derive-loop.1': ['crash'], 'derive-loop.2': ['derive'], 'derive-loop.3': ['derive'], 'derive-loop.4': ['derive'], 'derive-loop.5': ['crash'],
  'derive-loop.6': ['cut'], 'derive-loop.7': ['cut'], 'derive-loop.8': ['cut-one'], 'derive-loop.9': ['crash', 'derive'],
  'joined-slots.1': ['crash'], 'joined-slots.2': ['derive'], 'srchi-marks.6': ['crash'], 'srchi-marks.9': ['derive'],
  'srchi-marks.10': ['crash', 'derive'], 'srchi-marks.11': ['crash'], 'srchi-marks.12': ['derive'], 'srchi-marks.14': ['crash', 'derive'],
  'input-recorder.1': ['base'], 'input-recorder.2': ['base'], 'input-recorder.3': ['base'], 'input-recorder.6': ['base'],
}

type Half = 'rust' | 'ts'

/** Whether a kept output is read again (`--resume`): never by default, since the code may have moved. */
let resume = false

/** A process's output, kept in `<out>/<key>.txt`, and with `--resume` read again when there. */
const cached = async (out: string, key: string, run: () => Promise<string>): Promise<string> => {
  const file = path.join(out, `${key.replace(/[^a-z0-9.,:+-]/gi, '_')}.txt`)
  if (resume && existsSync(file)) return readFileSync(file, 'utf8')
  const text = await run()
  writeFileSync(file, text)
  return text
}

/** A command's stdout and stderr, and its exit code on the first line. */
const exec = (cmd: string, args: readonly string[], env: Readonly<Record<string, string>> = {}): Promise<string> => new Promise((resolve) => {
  const p = spawn(cmd, args, { cwd: ROOT, env: { ...process.env, ...env }, stdio: ['ignore', 'pipe', 'pipe'] })
  let text = ''
  p.stdout.on('data', (b: Buffer) => { text += b.toString() })
  p.stderr.on('data', (b: Buffer) => { text += b.toString() })
  p.on('close', (code) => resolve(`exit ${code}\n${text}`))
})

/** Runs `jobs` at a time, in order. */
const pool = async <T>(items: readonly T[], jobs: number, f: (x: T) => Promise<void>): Promise<void> => {
  let next = 0
  await Promise.all(Array.from({ length: jobs }, async () => {
    while (next < items.length) await f(items[next++] as T)
  }))
}

const main = async (argv: readonly string[]): Promise<number> => {
  let out = path.join(ROOT, 'target', 'world', 'tally')
  let jobs = 2, tables = false
  for (let k = 0; k < argv.length; k += 2) {
    if (argv[k] === '--tables' || argv[k] === '--resume') {
      if (argv[k] === '--tables') tables = true
      else resume = true
      k--
    } else if (argv[k] === '--out' && argv[k + 1] !== undefined) out = path.resolve(argv[k + 1] as string)
    else if (argv[k] === '--jobs' && /^[1-9]$/.test(argv[k + 1] ?? '')) jobs = Number(argv[k + 1])
    else {
      process.stderr.write(`world/tally.ts: no option ${argv[k] ?? ''}\n`)
      return 2
    }
  }
  mkdirSync(out, { recursive: true })
  const node = process.execPath
  const simRun = path.join(ROOT, 'target', 'release', 'sim-run')

  // The ids, each page's switched ones: a site, or 4.4's count with none (NO_SITE).
  const ledger = JSON.parse(readFileSync(path.join(ROOT, 'spec', 'ledger.json'), 'utf8')) as { id: string, slice: number }[]
  const scan = JSON.parse((await exec(node, ['tools/rule-scan.mjs', '--json'])).replace(/^exit \d+\n/, '')) as { file: string, id: string }[]
  const halves = new Map<string, Set<Half>>()
  for (const s of scan) {
    const h = halves.get(s.id) ?? new Set<Half>()
    h.add(s.file.endsWith('.rs') ? 'rust' : 'ts')
    halves.set(s.id, h)
  }
  const pages = PAGES.map((p) => {
    const ids = p.ids.flatMap((id) => id === 'subscribe.*' ? ledger.filter((r) => r.id.startsWith('subscribe.') && r.slice === 1).map((r) => r.id) : [id])
    return { ...p, ids: ids.filter((id) => halves.has(id) || id in NO_SITE) }
  })
  for (const p of pages) if (p.ids.length !== p.switched) process.stderr.write(`tally: ${p.page} has ${p.ids.length} switched ids, 4.4 counts ${p.switched}\n`)

  // Named tests: the TypeScript halves, by tools/bite.mjs.
  const tsRed = new Map<string, string>()
  const biteText = await cached(out, 'bite', () => exec(node, ['tools/bite.mjs']))
  for (const m of biteText.matchAll(/^\s+(\S+)\s+red: /gm)) tsRed.set(m[1] as string, 'tools/bite.mjs')
  // The Rust bites: each `*_off_bites` test of the kernel's and the ids it names; then flow's list and io's.
  const rsRed = new Map<string, string>()
  const testDir = path.join(ROOT, 'crates', 'kernel', 'tests')
  // A test's source: its file, then the folder of each module it names.
  const testSource = (file: string): string => {
    const src = readFileSync(path.join(testDir, file), 'utf8')
    const folders = [...src.matchAll(/^mod (\w+);/gm)].map((m) => path.join(testDir, m[1] as string)).filter((d) => existsSync(d))
    return [src, ...folders.flatMap((d) => readdirSync(d).map((f) => readFileSync(path.join(d, f), 'utf8')))].join('\n')
  }
  const kernelTests = readdirSync(testDir).filter((f) => f.endsWith('.rs') && testSource(f).includes('_off_bites()')).map((f) => f.slice(0, -3))
  const offBites = await cached(out, 'cargo-off-bites', () => exec('cargo', ['test', '--release', '-j', '2', '-p', 'kernel', '--features', 'switch', ...kernelTests.flatMap((t) => ['--test', t]), '--', '_off_bites']))
  for (const t of kernelTests) {
    const src = testSource(`${t}.rs`)
    for (const m of src.matchAll(/fn (\w+_off_bites)\(\)([\s\S]*?)(?=\nfn |\n#\[test\]|$)/g)) {
      if (!new RegExp(`^test (?:\\w+::)*${m[1]} \\.\\.\\. ok$`, 'm').test(offBites)) continue
      for (const b of (m[2] as string).matchAll(/bites(?:_saying|_each)?\(\s*"([a-z-]+\.\d+)"/g)) rsRed.set(b[1] as string, `${t}.rs ${m[1]}`)
    }
  }
  for (const c of ['flow', 'io']) {
    const plants = await cached(out, `cargo-${c}-plants`, () => exec('cargo', ['test', '--release', '-j', '2', '-p', c, '--test', 'plants']))
    if (!/^exit 0/.test(plants)) continue
    const src = readFileSync(path.join(ROOT, 'crates', c, 'tests', 'plants.rs'), 'utf8')
    for (const m of src.matchAll(/\("([a-z-]+\.\d+)", "\w+"\)/g)) if (!rsRed.has(m[1] as string)) rsRed.set(m[1] as string, `${c} plants.rs`)
  }
  // The kernel's event tables, for each Rust half with no table yet.
  for (const [id, h] of halves) {
    if (!h.has('rust') || rsRed.has(id)) continue
    const text = await cached(out, `kernel-events-${id}`, () => exec(simRun, ['kernel-events', '--off', id]))
    if (new RegExp(`^ok kernel-events --off ${id.replace('.', '\\.')}: it bites`, 'm').test(text)) rsRed.set(id, 'kernel-events')
  }

  // Seeds: the kernel's in its leader-path world; every other half by the runner's --plant.
  const lead = await cached(out, 'lead-plants', () => exec(simRun, ['lead-plants', '--option', 'kag-c0']))
  const leadCaught = new Set([...lead.matchAll(/^caught ([a-z-]+\.\d+)/gm)].map((m) => m[1] as string))
  const t4Line = /^T4: .*$/m.exec(lead)?.[0] ?? 'T4: no line'
  const wasm = modulePath()
  interface Plant { id: string, off: string, halves: Half[], configs: readonly string[], key: string }
  const plants: Plant[] = []
  const kernelIds = new Set(pages[0]?.ids ?? [])
  for (const [id, h] of halves) {
    const site = SITES.find((s) => s.id === id)
    if (site !== undefined && site.side === 'both' && !(id in SEEDED)) plants.push({ id, off: id, halves: ['rust', 'ts'], configs: configsOf(id), key: id })
    else for (const half of h) {
      if (half === 'rust' && kernelIds.has(id)) continue
      const configs = SEEDED[id] ?? (site !== undefined && site.side === half ? configsOf(id) : null)
      if (configs !== null) plants.push({ id, off: `${id}:${half}`, halves: [half], configs, key: `${id}:${half}` })
    }
  }
  const seeded = new Map<string, string>()
  await pool(tables ? [] : plants, jobs, async (p) => {
    for (const c of p.configs) {
      const [config, ...extra] = c.split(' ')
      const text = await cached(out, `plant-${p.key}-${c}`, () => exec(node, ['--experimental-strip-types', '--no-warnings', 'world/run.ts', '--plant', config as string, '--seeds', '1..20', ...extra], { FERO_WASM: wasm, RULE_OFF: p.off }))
      const ok = /^ok plant .*$/m.exec(text)
      if (ok !== null) {
        for (const h of p.halves) seeded.set(`${p.id}:${h}`, `${c}: ${ok[0].replace(/^ok plant \S+ red on /, '').slice(0, 90)}`)
        process.stderr.write(`plant ${p.off}: red on ${c}\n`)
        return
      }
      // A seed red with every rule on, or a command that did not run, stops the plant.
      if (!/^FAIL plant \S+: no seed of/m.test(text)) {
        process.stderr.write(`plant ${p.off} on ${c}: no reading: ${text.split('\n').filter((l) => l !== '').at(-1) ?? ''}\n`)
        return
      }
    }
    process.stderr.write(`plant ${p.off}: green on ${p.configs.join(', ')}\n`)
  })
  for (const id of leadCaught) seeded.set(`${id}:rust`, 'lead-plants')

  // The reading.
  const lines: string[] = []
  let all = 0, caughtAll = 0, seedAll = 0, pagesMet = true
  const results: string[] = []
  for (const p of pages) {
    let caught = 0, bySeed = 0
    const missed: string[] = []
    for (const id of p.ids) {
      const hs = [...(halves.get(id) ?? [])].sort()
      const parts = hs.map((h) => {
        const table = h === 'ts' ? tsRed.get(id) : rsRed.get(id)
        const seed = seeded.get(`${id}:${h}`)
        return { h, table, seed }
      })
      const ok = hs.length > 0 && parts.every((x) => x.table !== undefined || x.seed !== undefined)
      const okSeed = hs.length > 0 && parts.every((x) => x.seed !== undefined)
      if (ok) caught++
      if (okSeed) bySeed++
      const why = hs.length === 0 ? (NO_SITE[id] ?? 'no site') : parts.map((x) => `${x.h}: table ${x.table ?? '-'}, seed ${x.seed ?? '-'}`).join('; ')
      if (!ok) missed.push(`${id} (${why})`)
      results.push(`${p.page} ${id}: ${ok ? 'caught' : 'NOT caught'}${okSeed ? ', by a seed' : ''}; ${why}`)
    }
    all += p.switched
    if (caught < p.bar) pagesMet = false
    caughtAll += caught
    seedAll += bySeed
    lines.push(`page ${p.page}: ${caught} of ${p.switched} caught, bar ${p.bar}: ${caught >= p.bar ? 'met' : 'NOT met'}; ${bySeed} by seeds alone${missed.length === 0 ? '' : `; not caught: ${missed.join(', ')}`}`)
  }
  // The client page's own reading: its sites caught by a seed, bar 39 of 62.
  const sites = SITES.filter((s) => s.side === 'both' ? seeded.has(`${s.id}:rust`) && seeded.has(`${s.id}:ts`) : seeded.has(`${s.id}:${s.side}`)).length
  lines.push(`client sites: ${sites} of 62 caught by a seed, bar 39: ${sites >= 39 ? 'met' : 'NOT met'}`)
  lines.push(`kernel lead-plants: ${t4Line}`)
  const met = caughtAll >= SLICE.bar && pagesMet
  lines.push(`${met ? 'ok' : 'FAIL'} tally: ${caughtAll} of ${SLICE.all} caught, bar ${SLICE.bar}; ${seedAll} by seeds alone (${all} switched ids counted)`)
  const text = [...results, ...lines].join('\n') + '\n'
  writeFileSync(path.join(out, 'tally.txt'), text)
  console.log(text.trimEnd())
  return met ? 0 : 1
}

process.exitCode = await main(process.argv.slice(2))
