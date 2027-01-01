// TEST-02's check, `same-bytes` with `--again` (spec/RECORDER.md 2.9 and 5.1): world/again.ts. The
// order runs each seed twice with another between; the options it goes not with are refused; a
// green `--again` run ends `..., again`; and check 1 is red, naming where the traces part, in a
// copy of the tree whose own writes carry the process's id, which runs A, B, A the same in one
// process and differs between two. And each site world/plant.ts changes is where it says.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { readFileSync, rmSync } from 'node:fs'
import path from 'node:path'
import { readArgs } from '../options.ts'
import { Again, Second, againOrder } from '../again.ts'
import type { SeedTrace } from '../tape.ts'
import { SITES, copy, run } from '../plant.ts'
import { ROOT, modulePath } from '../wasm.ts'

const wasm = modulePath()
const RUN = path.join(ROOT, 'world', 'run.ts')

test('each plant\'s site is in its file once', () => {
  assert.deepEqual(SITES.filter(([file, site]) => readFileSync(path.join(ROOT, file), 'utf8').split(site).length !== 2), [])
})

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
  const at = copy('pid', { set: "    set: (path, value, opts) => write(path, 'set', { v: value, pid: process.pid }, opts),\n", top: '' })
  t.after(() => { rmSync(at, { recursive: true, force: true }) })
  const r = run(at, wasm, ['--config', 'base', '--seeds', '1..2', '--again'])
  assert.equal(r.code, 1, r.out + r.err)
  assert.match(r.out, /^FAIL world base seed 1 at its end: monitor: same-bytes: base seed 1 ran in two processes: base 1 [^/]* \(trace [0-9a-f]{16}\) \/ base 1 [^;]*; server \d life \d+ event \d+ kind 24$/m)
  assert.doesNotMatch(r.out, /^ok world/m)
  // The trace kept here, and the third process's, in a fresh folder of the system's temporary folder.
  assert.match(r.err, /^trace: .*\/base-1$/m)
  const third = /^trace of the third process: (.*)$/m.exec(r.err)?.[1] ?? ''
  assert.match(third, /fero-world-[^/]*\/base-1$/)
  rmSync(path.dirname(third), { recursive: true, force: true })
})

test('check 2: a second run with the same line and another trace is red, naming where the traces part', () => {
  const trace = (last: number): SeedTrace => [{ tapes: [[new Uint8Array(36)]], journal: Uint8Array.of(1, 2, last) }]
  const a = new Again('solo')
  assert.equal(a.ran({ seed: 4, again: false, filler: false }, 'line', trace(3)), null)
  assert.match(a.ran({ seed: 4, again: true, filler: false }, 'line', trace(9)) ?? '', /^monitor: same-bytes: solo seed 4 ran A, B, A: line \/ line; server 0 journal byte 2$/)
  // The same line and the same trace stay green.
  assert.equal(a.ran({ seed: 5, again: false, filler: false }, 'line', trace(3)), null)
  assert.equal(a.ran({ seed: 5, again: true, filler: false }, 'line', trace(3)), null)
})

test('check 1: the second process is held to the trace digest as well as the line', async () => {
  const argv = ['--config', 'solo', '--seeds', '1..1']
  const out = spawnSync(process.execPath, [RUN, ...argv, '--digests'], { encoding: 'utf8', env: { ...process.env, FERO_WASM: wasm, RULE_OFF: '' } }).stdout
  const line = /^(solo 1 .*)$/m.exec(out)?.[1] ?? '', digest = /^trace solo 1 ([0-9a-f]{16})$/m.exec(out)?.[1] ?? ''
  assert.ok(line !== '' && digest !== '', out)
  const env = { ...process.env, RULE_OFF: '' }
  const alike = await new Second(argv, env, wasm).parted(new Map([['solo 1', { line, digest }]]))
  assert.equal(alike, null)
  const other = await new Second(argv, env, wasm).parted(new Map([['solo 1', { line, digest: '0'.repeat(16) }]]))
  assert.equal(other?.seed, 1)
  assert.match(other?.there ?? '', new RegExp(`trace ${digest}\\)$`))
})
