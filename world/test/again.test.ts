// TEST-02's check, `same-bytes` with `--again` (spec/RECORDER.md 2.9 and 5.1, as built at R4):
// world/again.ts. The order runs each seed twice with another between; the options it goes not
// with are refused; a green `--again` run ends `..., again`; and check 1 is red, naming where the
// traces part, in a copy of the tree whose own writes carry the process's id, which runs A, B, A
// the same in one process and differs between two.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { rmSync } from 'node:fs'
import path from 'node:path'
import { readArgs } from '../run.ts'
import { againOrder } from '../again.ts'
import { copy, run } from '../plant.ts'
import { ROOT, modulePath } from '../wasm.ts'

const wasm = modulePath()
const RUN = path.join(ROOT, 'world', 'run.ts')

test('--again\'s order: each seed twice with another between, and a range of one takes a + 1 as its B', () => {
  const show = (seeds: number[]): string => againOrder(seeds).map((x) => `${x.seed}${x.again ? '*' : x.filler ? '~' : ''}`).join(' ')
  assert.equal(show([1, 2, 3, 4]), '1 2 1* 3 2* 4 3* 4*')
  assert.equal(show([7]), '7 8~ 7*')
  assert.equal(show([]), '')
})

test('readArgs: --again, and what it goes not with', () => {
  assert.equal(readArgs(['--again'], {}).again, true)
  assert.equal(readArgs([], {}).again, false)
  assert.throws(() => readArgs(['--every', 'off', '--again'], {}), /read the tapes, which --every off leaves empty/)
  assert.throws(() => readArgs(['--plant', 'base', '--again'], { RULE_OFF: 'links.2' }), /--again goes not with --plant/)
})

test('the command: --again green on solo, its ok line waiting for the second process', () => {
  const r = spawnSync(process.execPath, [RUN, '--config', 'solo', '--seeds', '1..2', '--again'], { encoding: 'utf8', env: { ...process.env, FERO_WASM: wasm, RULE_OFF: '' } })
  assert.equal(r.status, 0, r.stdout + r.stderr)
  assert.match(r.stdout, /^solo 1 [^\n]*\nsolo 2 [^\n]*\nok world: solo seeds 1\.\.2, 2 green, typescript clients, again\n$/)
  // Each seed ran twice here.
  assert.match(r.stderr, /^tape solo: 4 seeds read;/m)
})

test('check 1: a copy whose own writes carry the process\'s id runs A, B, A the same, and two processes not', (t) => {
  const at = copy('pid', { set: "    set: (path, value, opts) => write(path, 'update', { v: value, pid: process.pid }, opts),\n", top: '' })
  t.after(() => { rmSync(at, { recursive: true, force: true }) })
  const r = run(at, wasm, ['--config', 'base', '--seeds', '1..2', '--again'])
  assert.equal(r.code, 1, r.out + r.err)
  assert.match(r.out, /^FAIL world base seed 1 at its end: monitor: same-bytes: base seed 1 ran in two processes: base 1 [^/]* \(trace [0-9a-f]{16}\) \/ base 1 [^;]*; server \d life \d+ event \d+ kind 8$/m)
  assert.doesNotMatch(r.out, /^ok world/m)
  // The trace kept here, and the third process's, in a fresh folder of the system's temporary folder.
  assert.match(r.err, /^trace: .*\/base-1$/m)
  const third = /^trace of the third process: (.*)$/m.exec(r.err)?.[1] ?? ''
  assert.match(third, /fero-world-[^/]*\/base-1$/)
  rmSync(path.dirname(third), { recursive: true, force: true })
})
