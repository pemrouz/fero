// RP7 and RP8 (spec/RECORDER.md 5.1): TEST-02's check against a seed that does not run the same
// twice. Each makes a copy of the tree in the system's temporary folder, plants one change at one
// site there, and runs the copy's runner on seeds 1 to 3 of `base`:
//   RP8: server/open.ts's handle writes each value its `set` is given as `{ v, id }`, `id` from a
//        counter at module level that no reset clears. Two processes must give the same lines,
//        since each runs the seeds in the same order (check 1 is blind to it), and `--again` must
//        be red by `same-bytes`, A, B, A.
//   RP7: the same site writes `{ v, at }`, `at` read from the real clock through
//        globalThis['Da' + 'te'], which the clock lint cannot see. Two processes must give lines
//        that differ, and `--again` must be red by `same-bytes`.
//
// RP9 and RP5's 1a twin (spec/RECORDER.md 2.7), replay's own:
//   RP9: 100 tapes of `base` seeds from 1 on, each with two neighbouring inputs swapped and its
//        digests left in place, each replayed (world/replay.ts); at least one must differ, at
//        least 10 of them by `its effects` with no fault, and the share is printed. No copy of the tree.
//   RP5: a copy of the tree in which world/tape.ts, reading a trace after a trap, drops the step
//        under way's record. The copy's `world/replay.ts --fault` must be red by `the trace
//        replays with no fault`, and this tree's green.
//
// RP11 (spec/RECORDER.md 2.8), the replay of one method call:
//   RP11: a copy of the tree in which world/server-app.ts's `stamp` counts its calls in a
//        variable at module level and writes `(v + count) % 1000`, a whole number below 1,000 as
//        the value it is given is. The copy's runner on `methods` seeds 1 to 3 must be red by
//        `call-replay`, naming a `stamp` call and `its write 1` of a hand-in; this tree's runner
//        on the same seeds must be green.
//
// RP10 (spec/RECORDER.md 2.10), the viewer's:
//   RP10: this tree's runner keeps the traces of `base` seeds 1 to 3 (`--keep`), with their
//        histories; then a copy of the tree in which world/trace.ts joins an answer to its ask by
//        the ask number alone, leaving out the link and the life. The copy's `world/view.ts
//        --check` on those traces must be red by `its answer`, and this tree's green.
//
//   node world/plant.ts RP5|RP7|RP8|RP9|RP10|RP11
//       ends `ok plant <RP>: ...`, or `FAIL plant <RP>: ...` with the copy kept; exit 0 or 1,
//       2 for a command it cannot run.
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { spawnSync } from 'node:child_process'
import os from 'node:os'
import path from 'node:path'
import { RP9_EFFECTS, rp9 } from './replay.ts'
import { ROOT, loadModule, modulePath } from './wasm.ts'

/** The site: the handle's `set`, as server/open.ts has it. */
const SITE = "    set: (path, value, opts) => write(path, 'set', value, opts),\n"
const PLANTS: Readonly<Record<string, { set: string, top: string, twoSame: boolean }>> = {
  RP8: {
    set: "    set: (path, value, opts) => write(path, 'set', { v: value, id: ++rp8 }, opts),\n",
    top: '\n// RP8, planted: a counter at module level that no reset clears.\nlet rp8 = 0\n',
    twoSame: true,
  },
  RP7: {
    set: "    set: (path, value, opts) => write(path, 'set', { v: value, at: (globalThis as any)['Da' + 'te'].now() }, opts),\n",
    top: '',
    twoSame: false,
  },
}
const SEEDS = ['--config', 'base', '--seeds', '1..3']

/** RP5's site: world/tape.ts reads the step under way's record from the room after a trap. */
const RP5_SITE = '      if (room > before && mem[at + before] !== 0) {\n'
const RP5 = { set: '      // RP5, planted: the step under way\'s record dropped.\n      if (room > before && mem[at + before] !== 0 && room < 0) {\n', top: '' }

/**
 * A copy of the tree in the system's temporary folder: client/, server/, world/, debug/ and the
 * ledger, with `node_modules` linked, and the site in `file` (the handle's `set` in server/open.ts unless
 * named) made `plant.set`, with `plant.top` at the file's end. Gives its folder.
 */
export const copy = (name: string, plant: { set: string, top: string }, file = path.join('server', 'open.ts'), site = SITE): string => {
  const at = mkdtempSync(path.join(os.tmpdir(), `fero-${name}-`))
  for (const dir of ['client', 'server', 'world', 'debug']) cpSync(path.join(ROOT, dir), path.join(at, dir), { recursive: true })
  mkdirSync(path.join(at, 'spec'))
  cpSync(path.join(ROOT, 'spec', 'ledger.json'), path.join(at, 'spec', 'ledger.json'))
  symlinkSync(path.join(ROOT, 'node_modules'), path.join(at, 'node_modules'), 'dir')
  const into = path.join(at, file)
  const text = readFileSync(into, 'utf8')
  if (text.split(site).length !== 2) throw new Error(`the site is not once in ${file}: ${site.trim()}`)
  writeFileSync(into, text.replace(site, plant.set) + plant.top)
  return at
}

/** RP5's twin: the copy's fault check red with no fault, this tree's green. */
const rp5 = (wasm: string): number => {
  const at = copy('RP5', RP5, path.join('world', 'tape.ts'), RP5_SITE)
  const fault = (root: string): { code: number | null, out: string } => {
    const r = spawnSync(process.execPath, [path.join(root, 'world', 'replay.ts'), '--fault'], { encoding: 'utf8', env: { ...process.env, FERO_WASM: wasm, RULE_OFF: '' } })
    return { code: r.status, out: r.stdout + r.stderr }
  }
  const planted = fault(at), clean = fault(ROOT)
  const red = planted.out.split('\n').find((l) => l.startsWith('FAIL replay fault: '))
  if (planted.code !== 1 || red === undefined || !red.startsWith('FAIL replay fault: the trace replays with no fault')) {
    console.log(`FAIL plant RP5: the copy's fault check was not red by a trace that replays with no fault: ${planted.out}; the copy is kept at ${at}`)
    return 1
  }
  if (clean.code !== 0) {
    console.log(`FAIL plant RP5: this tree's fault check is not green: ${clean.out}`)
    return 1
  }
  rmSync(at, { recursive: true, force: true })
  console.log(`ok plant RP5: the copy's fault check red, ${red.slice('FAIL replay fault: '.length).replace(/; trace: .*$/, '')}; this tree's green`)
  return 0
}

/** RP11's site: `stamp`'s write, as world/server-app.ts's method table has it. */
const RP11_SITE = '    stamp: (v, ctx) => {\n      inStep(ctx.at as unknown as At, v)\n'
const RP11 = {
  set: '    stamp: (v, ctx) => {\n      inStep(ctx.at as unknown as At, (v + ++rp11) % 1000)\n',
  top: '\n// RP11, planted: a handler that counts its calls in a variable at module level.\nlet rp11 = 0\n',
}
const METHODS = ['--config', 'methods', '--seeds', '1..3']

/** RP11: the copy's `methods` seeds red by `call-replay` on a `stamp` call's write, this tree's green. */
const rp11 = (wasm: string): number => {
  const at = copy('RP11', RP11, path.join('world', 'server-app.ts'), RP11_SITE)
  const planted = run(at, wasm, METHODS)
  const red = planted.out.split('\n').find((l) => l.startsWith('FAIL world methods seed '))
  const want = /: monitor: call-replay: server \d+ life \d+ call \d+ on link \d+ \(stamp on [^)]+\): differs at input \d+ \(event \d+\): question \d+: its write 1$/
  if (planted.code !== 1 || red === undefined || !want.test(red)) {
    console.log(`FAIL plant RP11: the copy's runner was not red by call-replay on a stamp call's write 1: ${planted.out}${planted.err}; the copy is kept at ${at}`)
    return 1
  }
  const clean = run(ROOT, wasm, METHODS)
  if (clean.code !== 0 || !clean.out.includes('ok world: methods seeds 1..3, 3 green')) {
    console.log(`FAIL plant RP11: this tree's runner is not green on the same seeds: ${clean.out}${clean.err}`)
    return 1
  }
  rmSync(at, { recursive: true, force: true })
  console.log(`ok plant RP11: red, ${red.slice('FAIL world '.length)}; this tree's green`)
  return 0
}

/** RP10's site: the key by which the viewer joins an answer to an ask, as world/trace.ts has it. */
const RP10_KEY = 'const joinKey = (x: { readonly s: number, readonly l: number, readonly link: number, readonly ask: number }): string => '
const RP10_SITE = RP10_KEY + '`${x.s}/${x.l}/${x.link}/${x.ask}`\n'
const RP10 = { set: '// RP10, planted: an answer joined to its ask by the ask number alone.\n' + RP10_KEY + '`${x.s}/${x.ask}`\n', top: '' }

/** Each plant's site, held to be in its file once (test/again.test.ts), since no gate runs the plants. */
export const SITES: readonly (readonly [file: string, site: string])[] = [['server/open.ts', SITE], ['world/tape.ts', RP5_SITE], ['world/server-app.ts', RP11_SITE], ['world/trace.ts', RP10_SITE]]

/** RP10: on traces this tree's runner kept, the copy's viewer check red by `its answer`, this tree's green. */
const rp10 = (wasm: string): number => {
  const traces = mkdtempSync(path.join(os.tmpdir(), 'fero-RP10-traces-'))
  const kept = run(ROOT, wasm, [...SEEDS, '--keep', traces])
  if (kept.code !== 0) {
    console.log(`FAIL plant RP10: this tree's runner did not keep three green traces: ${kept.out}${kept.err}`)
    return 1
  }
  const folders = [1, 2, 3].map((n) => path.join(traces, `base-${n}`))
  const at = copy('RP10', RP10, path.join('world', 'trace.ts'), RP10_SITE)
  const check = (root: string): { code: number | null, out: string } => {
    const r = spawnSync(process.execPath, [path.join(root, 'world', 'view.ts'), '--check', ...folders], { encoding: 'utf8', env: { ...process.env, FERO_WASM: wasm, RULE_OFF: '' } })
    return { code: r.status, out: (r.stdout + r.stderr).split(traces + path.sep).join('') }
  }
  const planted = check(at), clean = check(ROOT)
  const red = planted.out.split('\n').find((l) => l.startsWith('FAIL view '))
  if (planted.code !== 1 || red === undefined || !/: its answer: \d+ found to ask \d+ on link \d+ of server \d+ life \d+(?: thread \d+)?$/.test(red)) {
    console.log(`FAIL plant RP10: the copy's viewer check was not red by its answer: ${planted.out}; the copy is kept at ${at}, the traces at ${traces}`)
    return 1
  }
  if (clean.code !== 0 || !clean.out.includes('ok view: 3 traces, ')) {
    console.log(`FAIL plant RP10: this tree's viewer check is not green on the same traces: ${clean.out}; the traces are kept at ${traces}`)
    return 1
  }
  rmSync(at, { recursive: true, force: true })
  rmSync(traces, { recursive: true, force: true })
  console.log(`ok plant RP10: red, ${red.slice('FAIL view '.length)}; this tree's green`)
  return 0
}

/** The copy's runner, in a process of its own. */
export const run = (at: string, wasm: string, args: string[]): { code: number | null, out: string, err: string } => {
  const r = spawnSync(process.execPath, [path.join(at, 'world', 'run.ts'), ...args], { encoding: 'utf8', env: { ...process.env, FERO_WASM: wasm, RULE_OFF: '' } })
  return { code: r.status, out: r.stdout, err: r.stderr }
}

const seedLines = (out: string): string => out.split('\n').filter((l) => /^base \d+ /.test(l)).join('\n')

export const main = async (argv: readonly string[]): Promise<number> => {
  const rp = argv[0] ?? ''
  const plant = PLANTS[rp]
  if ((plant === undefined && rp !== 'RP5' && rp !== 'RP9' && rp !== 'RP10' && rp !== 'RP11') || argv.length !== 1) {
    process.stderr.write(`usage: node world/plant.ts RP5|${Object.keys(PLANTS).join('|')}|RP9|RP10|RP11\n`)
    return 2
  }
  const wasm = modulePath()
  if (rp === 'RP5') return rp5(wasm)
  if (rp === 'RP10') return rp10(wasm)
  if (rp === 'RP11') return rp11(wasm)
  if (rp === 'RP9') {
    const r = await rp9(loadModule(wasm))
    if (r.differ === 0) {
      console.log(`FAIL plant RP9: no replay of ${r.tapes} tapes with two neighbouring inputs swapped differs`)
      return 1
    }
    if (r.effects < RP9_EFFECTS) {
      console.log(`FAIL plant RP9: only ${r.effects} of ${r.tapes} tapes differ by their effects, with no fault; the floor is ${RP9_EFFECTS} (${r.differ} differ, ${r.faults} by a fault)`)
      return 1
    }
    console.log(`ok plant RP9: ${r.differ} of ${r.tapes} tapes differ (${r.faults} by a fault, ${r.effects} by its effects), from ${r.seeds} seeds of base`)
    return 0
  }
  if (plant === undefined) return 2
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
  process.exitCode = await main(process.argv.slice(2))
}
