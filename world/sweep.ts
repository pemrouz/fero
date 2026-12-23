// The sweep (server/DESIGN.md 6, S8's picks 2 to 4): each configuration's seeds in shards
// through the runner (`world/run.ts --config <c> --seeds <a>..<b> --shard <i>/<n>`, V5-32), at
// most `--jobs` processes at once, configuration after configuration. Each shard's seed lines
// and its error stream go to files of their own under `<out>/shards/`; with `--resume` a shard
// whose file already holds its `ok world` or `FAIL world` line is not run again, so a restart
// loses only the shards under way (never by default, since the code may have moved). Then, a
// configuration a file, `<out>/<config>.txt`: its seed lines in seed order and its `ok world` line, or its `FAIL`
// lines; and `<out>/summary.txt`: a line a configuration (seeds, green, red, the time a seed)
// and its reach lines summed over its shards, each count still at 0 named.
//
//   node world/sweep.ts [--configs a,b] [--seeds 1..1000] [--shards 10] [--jobs 2] [--threads one|group|shared2|shared3|shared4] [--out <dir>] [--resume] [--kept]
//       ends `ok sweep: <n> configurations, <m> seeds green`, or `FAIL sweep: ...`.
//       `--out` is `target/world/sweep/` when none is named; `--threads` is the runner's
//       (a kernel thread a group when none is named), and names each shard's files. With `--kept`
//       each seed's line must also be the one kept in `world/sweep/` (`world/sweep/one/` under
//       `--threads one`): a change that moves one says so, and makes the kept files again.
import { spawn } from 'node:child_process'
import { closeSync, existsSync, mkdirSync, openSync, readFileSync, writeFileSync } from 'node:fs'
import path from 'node:path'
import { CONFIGS, DEFAULT_THREADS, ROOT, SEEDED, THREADS, modulePath } from './wasm.ts'
import type { Threads } from './wasm.ts'

interface Args { configs: string[], from: number, to: number, shards: number, jobs: number, threads: Threads, out: string, resume: boolean, kept: boolean }

const readArgs = (argv: readonly string[]): Args => {
  const a: Args = { configs: [...SEEDED], from: 1, to: 1000, shards: 10, jobs: 2, threads: DEFAULT_THREADS, out: path.join(ROOT, 'target', 'world', 'sweep'), resume: false, kept: false }
  for (let k = 0; k < argv.length; k += 2) {
    const v = argv[k + 1] ?? ''
    if (argv[k] === '--resume' || argv[k] === '--kept') {
      a[argv[k] === '--resume' ? 'resume' : 'kept'] = true
      k--
    } else if (argv[k] === '--configs') {
      a.configs = v.split(',')
      for (const c of a.configs) if (!(CONFIGS as readonly string[]).includes(c)) throw new Error(`no configuration ${c}`)
    } else if (argv[k] === '--seeds') {
      const m = /^(\d+)\.\.(\d+)$/.exec(v)
      if (m === null || Number(m[1]) > Number(m[2])) throw new Error('--seeds is a..b')
      a.from = Number(m[1])
      a.to = Number(m[2])
    } else if (argv[k] === '--shards' || argv[k] === '--jobs') {
      if (!/^[1-9]\d{0,3}$/.test(v)) throw new Error(`${argv[k]} is a number above 0`)
      a[argv[k] === '--shards' ? 'shards' : 'jobs'] = Number(v)
    } else if (argv[k] === '--threads') {
      const t = THREADS.find((x) => x === v)
      if (t === undefined) throw new Error(`--threads is ${THREADS.join(' or ')}`)
      a.threads = t
    } else if (argv[k] === '--out' && v !== '') a.out = path.resolve(v)
    else throw new Error(`no option ${argv[k] ?? ''}`)
  }
  if (a.kept && a.threads !== 'one' && a.threads !== 'group') throw new Error('--kept holds lines under one and group only')
  return a
}

/** The first of `lines` that is not the kept one of its seed, or null (`--kept`). */
const moved = (a: Args, config: string, lines: readonly { seed: number, line: string }[]): string | null => {
  const kept = readFileSync(path.join(ROOT, 'world', 'sweep', a.threads === 'one' ? 'one' : '.', `${config}.txt`), 'utf8').split('\n')
  const m = lines.find((s) => kept[s.seed - 1] !== s.line)
  return m === undefined ? null : `FAIL kept: seed ${m.seed} gave "${m.line}", kept "${kept[m.seed - 1] ?? 'no line'}"`
}

/** A shard's files. */
const files = (a: Args, config: string, i: number): { out: string, err: string } => {
  const base = path.join(a.out, 'shards', `${config}.${a.threads}.${i}of${a.shards}`)
  return { out: `${base}.out`, err: `${base}.err` }
}

/** A shard is done when its file holds the runner's last word for it. */
/** A kept shard file is reused under `--resume` only if it ended and ran this very range. */
const done = (file: string, range: string): boolean =>
  existsSync(file) && readFileSync(file, 'utf8').split('\n').some((l) => /^ok world: \S+ seeds /.test(l) ? l.includes(` seeds ${range}, `) : l.startsWith('FAIL world'))

/** One shard through the runner, its streams straight to its files. */
const runShard = (a: Args, wasm: string, config: string, i: number): Promise<number> => new Promise((resolve) => {
  const f = files(a, config, i)
  const out = openSync(f.out, 'w'), err = openSync(f.err, 'w')
  const t0 = Date.now()
  const p = spawn(process.execPath, ['--experimental-strip-types', '--no-warnings', path.join(ROOT, 'world', 'run.ts'),
    '--config', config, '--seeds', `${a.from}..${a.to}`, '--shard', `${i}/${a.shards}`, '--threads', a.threads], {
    env: { ...process.env, FERO_WASM: wasm }, stdio: ['ignore', out, err],
  })
  p.on('close', (code) => {
    closeSync(out)
    closeSync(err)
    process.stderr.write(`shard ${config} ${i}/${a.shards}: exit ${code}, ${((Date.now() - t0) / 1000).toFixed(0)} s\n`)
    resolve(code ?? 1)
  })
})

/** Reach lines (`reach`, `client reach`, `fresh`, `lapse`, `lease`, since S6 `outputs`, since slice 1b's HT3 `refused` and `handoffs`): `<what> <config>: <words> <n>, ...`. */
const REACH = /^(reach|client reach|fresh|lapse|lease|outputs|refused|handoffs) (\S+): (.*)$/

/** One configuration's shards read together: its file, its summary lines and whether it is green. */
const gather = (a: Args, config: string): { green: boolean, lines: string[] } => {
  const seeds: { seed: number, line: string }[] = []
  const fails: string[] = []
  const sums = new Map<string, Map<string, number>>()
  let ms = 0, timed = 0, oks = 0
  for (let i = 0; i < a.shards; i++) {
    const f = files(a, config, i)
    for (const line of (existsSync(f.out) ? readFileSync(f.out, 'utf8') : '').split('\n')) {
      const m = new RegExp(`^${config} (\\d+) `).exec(line)
      if (m !== null) seeds.push({ seed: Number(m[1]), line })
      else if (line.startsWith('FAIL')) fails.push(line)
      else if (line.startsWith(`ok world: ${config} seeds ${a.from}..${a.to}, `)) oks++
    }
    for (const line of (existsSync(f.err) ? readFileSync(f.err, 'utf8') : '').split('\n')) {
      const d = new RegExp(`^drain ${config}: (\\d+) seeds in (\\d+) ms`).exec(line)
      if (d !== null) {
        timed += Number(d[1])
        ms += Number(d[2])
      }
      const r = REACH.exec(line)
      if (r === null || r[2] !== config) continue
      const sum = sums.get(r[1] as string) ?? new Map<string, number>()
      for (const part of (r[3] as string).split(', ')) {
        const p = /^(.*\S) (\d+)$/.exec(part)
        if (p !== null) sum.set(p[1] as string, (sum.get(p[1] as string) ?? 0) + Number(p[2]))
      }
      sums.set(r[1] as string, sum)
    }
  }
  seeds.sort((x, y) => x.seed - y.seed)
  const want = a.to - a.from + 1
  // Each seed of the range once: a count alone would pass a seed twice and another missing.
  const once = new Set(seeds.map((s) => s.seed))
  const other = a.kept ? moved(a, config, seeds) : null
  const whole = once.size === seeds.length && seeds.every((s) => s.seed >= a.from && s.seed <= a.to)
  const green = fails.length === 0 && oks === a.shards && seeds.length === want && whole && other === null
  const range = `${a.from}..${a.to}`
  const last = green ? `ok world: ${config} seeds ${range}, ${seeds.length} green, typescript clients, ${a.shards} shards` : [...fails, ...(other === null ? [] : [other])].join('\n')
  writeFileSync(path.join(a.out, `${config}.txt`), [...seeds.map((s) => s.line), last, ''].join('\n'))
  const lines = [`sweep ${config}: seeds ${range}, ${seeds.length} green, ${fails.length} red, ${want - seeds.length - fails.length} not run; ${timed === 0 ? '-' : (ms / timed).toFixed(1)} ms a seed (provisional)`]
  for (const [what, sum] of sums) {
    const zero = [...sum].filter(([, n]) => n === 0).map(([k]) => k)
    lines.push(`  ${what}: ${[...sum].map(([k, n]) => `${k} ${n}`).join(', ')}${zero.length === 0 ? '' : `; at 0: ${zero.join(', ')}`}`)
  }
  if (!whole) lines.push(`  a seed twice, or outside ${range}: ${seeds.length} lines hold ${once.size} seeds`)
  if (other !== null) lines.push(`  ${other}`)
  for (const f of fails) lines.push(`  ${f}`)
  return { green, lines }
}

const main = async (argv: readonly string[]): Promise<number> => {
  let a: Args
  try {
    a = readArgs(argv)
  } catch (e) {
    process.stderr.write(`world/sweep.ts: ${(e as Error).message}\n`)
    return 2
  }
  mkdirSync(path.join(a.out, 'shards'), { recursive: true })
  const wasm = modulePath()
  const queue: { config: string, i: number }[] = []
  for (const config of a.configs) for (let i = 0; i < a.shards; i++) if (!a.resume || !done(files(a, config, i).out, `${a.from}..${a.to}`)) queue.push({ config, i })
  let next = 0
  const worker = async (): Promise<void> => {
    while (next < queue.length) {
      const s = queue[next++] as { config: string, i: number }
      await runShard(a, wasm, s.config, s.i)
    }
  }
  await Promise.all(Array.from({ length: a.jobs }, worker))
  const summary: string[] = []
  let green = 0, seeds = 0
  for (const config of a.configs) {
    const g = gather(a, config)
    summary.push(...g.lines)
    if (g.green) {
      green++
      seeds += a.to - a.from + 1
    }
  }
  const text = `${green} of ${a.configs.length} configurations green, ${seeds} seeds green`
  summary.push(green === a.configs.length ? `ok sweep: ${a.configs.length} configurations, ${seeds} seeds green` : `FAIL sweep: ${text}`)
  writeFileSync(path.join(a.out, 'summary.txt'), summary.join('\n') + '\n')
  console.log(summary.join('\n'))
  return green === a.configs.length ? 0 : 1
}

process.exitCode = await main(process.argv.slice(2))
