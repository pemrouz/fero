// RP7 and RP8 (spec/RECORDER.md 5.1, as built at R4): TEST-02's check against a seed that does
// not run the same twice. Each makes a copy of the tree in the system's temporary folder, plants
// one change at one site there, and runs the copy's runner on seeds 1 to 3 of `base`:
//   RP8: server/open.ts's handle writes each value its `set` is given as `{ v, id }`, `id` from a
//        counter at module level that no reset clears. Two processes must give the same lines,
//        since each runs the seeds in the same order (check 1 is blind to it), and `--again` must
//        be red by `same-bytes`, A, B, A.
//   RP7: the same site writes `{ v, at }`, `at` read from the real clock through
//        globalThis['Da' + 'te'], which the clock lint cannot see. Two processes must give lines
//        that differ, and `--again` must be red by `same-bytes`.
//
//   node world/plant.ts RP7|RP8
//       ends `ok plant <RP>: ...`, or `FAIL plant <RP>: ...` with the copy kept; exit 0 or 1,
//       2 for a command it cannot run.
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { spawnSync } from 'node:child_process'
import os from 'node:os'
import path from 'node:path'
import { ROOT, modulePath } from './wasm.ts'

/** The site: the handle's `set`, as server/open.ts has it. */
const SITE = "    set: (path, value, opts) => write(path, 'update', value, opts),\n"
const PLANTS: Readonly<Record<string, { set: string, top: string, twoSame: boolean }>> = {
  RP8: {
    set: "    set: (path, value, opts) => write(path, 'update', { v: value, id: ++rp8 }, opts),\n",
    top: '\n// RP8, planted: a counter at module level that no reset clears.\nlet rp8 = 0\n',
    twoSame: true,
  },
  RP7: {
    set: "    set: (path, value, opts) => write(path, 'update', { v: value, at: (globalThis as any)['Da' + 'te'].now() }, opts),\n",
    top: '',
    twoSame: false,
  },
}
const SEEDS = ['--config', 'base', '--seeds', '1..3']

/**
 * A copy of the tree in the system's temporary folder: client/, server/, world/ and the ledger,
 * with `node_modules` linked, and the handle's `set` in server/open.ts made `plant.set`, with
 * `plant.top` at the file's end. Gives its folder.
 */
export const copy = (name: string, plant: { set: string, top: string }): string => {
  const at = mkdtempSync(path.join(os.tmpdir(), `fero-${name}-`))
  for (const dir of ['client', 'server', 'world']) cpSync(path.join(ROOT, dir), path.join(at, dir), { recursive: true })
  mkdirSync(path.join(at, 'spec'))
  cpSync(path.join(ROOT, 'spec', 'ledger.json'), path.join(at, 'spec', 'ledger.json'))
  symlinkSync(path.join(ROOT, 'node_modules'), path.join(at, 'node_modules'), 'dir')
  const file = path.join(at, 'server', 'open.ts')
  const text = readFileSync(file, 'utf8')
  if (text.split(SITE).length !== 2) throw new Error(`the site is not once in server/open.ts: ${SITE.trim()}`)
  writeFileSync(file, text.replace(SITE, plant.set) + plant.top)
  return at
}

/** The copy's runner, in a process of its own. */
export const run = (at: string, wasm: string, args: string[]): { code: number | null, out: string, err: string } => {
  const r = spawnSync(process.execPath, [path.join(at, 'world', 'run.ts'), ...args], { encoding: 'utf8', env: { ...process.env, FERO_WASM: wasm, RULE_OFF: '' } })
  return { code: r.status, out: r.stdout, err: r.stderr }
}

const seedLines = (out: string): string => out.split('\n').filter((l) => /^base \d+ /.test(l)).join('\n')

export const main = (argv: readonly string[]): number => {
  const rp = argv[0] ?? ''
  const plant = PLANTS[rp]
  if (plant === undefined || argv.length !== 1) {
    process.stderr.write(`usage: node world/plant.ts ${Object.keys(PLANTS).join('|')}\n`)
    return 2
  }
  const wasm = modulePath()
  const at = copy(rp, plant)
  const fail = (why: string): number => {
    console.log(`FAIL plant ${rp}: ${why}; the copy is kept at ${at}`)
    return 1
  }
  // Check 1: two processes.
  const a = run(at, wasm, SEEDS), b = run(at, wasm, SEEDS)
  const la = seedLines(a.out), lb = seedLines(b.out)
  if (la.split('\n').length !== 3 || lb.split('\n').length !== 3) return fail(`the copy's runner did not print three seed lines: ${a.out}${b.out}`)
  if (plant.twoSame && la !== lb) return fail(`two processes gave other lines: ${la} / ${lb}`)
  if (!plant.twoSame && la === lb) return fail('two processes gave the same lines')
  // Check 2 with check 1: `--again`.
  const again = run(at, wasm, [...SEEDS, '--again'])
  const red = again.out.split('\n').find((l) => l.startsWith('FAIL world base seed '))
  const want = plant.twoSame ? /: monitor: same-bytes: base seed \d+ ran A, B, A: / : /: monitor: same-bytes: base seed \d+ ran /
  if (again.code !== 1 || red === undefined || !want.test(red)) return fail(`--again was not red by same-bytes as it must be: ${again.out}`)
  rmSync(at, { recursive: true, force: true })
  console.log(`ok plant ${rp}: two processes gave ${plant.twoSame ? 'the same' : 'other'} lines; --again red, ${red}`)
  return 0
}

if (process.argv[1] !== undefined && path.resolve(process.argv[1]) === path.resolve(ROOT, 'world', 'plant.ts')) {
  process.exitCode = main(process.argv.slice(2))
}
