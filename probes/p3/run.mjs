#!/usr/bin/env node
// Probe P3: the time to change. How long from a one-line edit of a Raft rule
// to 200 full-stack seeds run again?
//
//   node probes/p3/run.mjs prepare <profile>   a fresh copy of the crates, both builds, the seed check
//   node probes/p3/run.mjs series <profile>    one warm-up run, then the counted runs
//
// One run: make the canned edit, rebuild the native runner, rebuild the WASM
// module, run 200 seeds in a new Node process with `data` folding (as P2 ran
// them), undo the edit. Each step is timed alone. Then, not timed, the clean
// code is built again, so the next run starts from the clean build, as an
// edit does in real work.
//
// The edit is made in a copy of the workspace under WORK, never in this tree,
// so other work in the tree never sees it. It is undone at the end of each
// run, on any error, and on Ctrl-C. `prepare` makes the copy again each time.
//
// The reading (probes/README.md, "P3 and P4"): five counted runs. If any
// timed step spreads by more than 20 % of its median (largest less
// smallest), five more run. `judge.mjs` reads the result.
//
// WORK is where the copy and the builds go (default: target/p3 in the repo).
// DATA_DIR names the data checkout, as for P2. The result lands in
// results/<profile>.jsonl only when the series is done. QUICK=1 makes one
// counted run and keeps nothing: a try, not a reading.

import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { appendFileSync, copyFileSync, cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { cpus } from 'node:os'
import { dirname, join, relative, sep } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const root = join(here, '..', '..')
const [cmd, profile] = process.argv.slice(2)
if (!['prepare', 'series'].includes(cmd) || !profile) {
  console.error('usage: node probes/p3/run.mjs prepare|series <profile>')
  process.exit(2)
}
const WORK = process.env.WORK ?? join(root, 'target', 'p3')
const tree = join(WORK, 'tree')
const targetDir = join(WORK, 'target')
const W32 = 'wasm32-unknown-unknown'
const SEEDS = 200
const QUICK = process.env.QUICK === '1'
const FIRST = QUICK ? 1 : 5
const MORE = QUICK ? 0 : 5
const SPREAD = 0.2
const STEPS = ['nativeS', 'wasmS', 'seedsS']

// The canned edit. Rule raft-term-vote.2: a follower or candidate stands for
// election when its election timer runs out. With the edit the timer runs out
// one tick later. One line, one character; Raft stays safe, and the seeds'
// hashes change, which shows the edit is in the build that ran.
const EDIT = {
  rule: 'raft-term-vote.2',
  file: 'crates/raft/src/raft.rs',
  before: '        self.election_elapsed >= self.randomized_election_timeout\n',
  after: '        self.election_elapsed > self.randomized_election_timeout\n',
}

// The crates each build compiles again after the edit.
const REBUILT = { native: ['raft', 'sim', 'sim-run'], wasm: ['raft', 'sim', 'wasm'] }

// The workspace files the copy needs.
const COPY = ['Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', 'clippy.toml', 'rustfmt.toml', 'crates']

// A build sees only the profile: nothing from the caller's environment may
// change how it compiles or cache its work.
const env = { ...process.env }
for (const k of Object.keys(env)) {
  if (/^(CARGO_INCREMENTAL|CARGO_BUILD_|CARGO_PROFILE_|CARGO_TARGET_DIR|CARGO_ENCODED_RUSTFLAGS|RUSTFLAGS|RUSTC_WRAPPER|RUSTC_WORKSPACE_WRAPPER)/.test(k)) delete env[k]
}

const now = () => process.hrtime.bigint()
const secs = (t0) => +(Number(now() - t0) / 1e9).toFixed(3)
const sha = (s) => createHash('sha256').update(s).digest('hex')
const outDir = profile === 'dev' ? 'debug' : profile
const wasmPath = join(targetDir, W32, outDir, 'fero_sim.wasm')
const editPath = join(tree, EDIT.file)
const loadavg = () => { try { return readFileSync('/proc/loadavg', 'utf8').trim() } catch { return 'unknown' } }

function run(command, args, opts = {}) {
  const r = spawnSync(command, args, { cwd: tree, env, encoding: 'utf8', maxBuffer: 64 << 20, stdio: ['ignore', 'pipe', 'inherit'], ...opts })
  if (r.error) throw r.error
  if (r.status !== 0) throw new Error(`${command} ${args.join(' ')} stopped with ${r.status ?? r.signal}${r.stderr ? `\n${r.stderr}` : ''}`)
  return r.stdout
}

const buildNative = () => { const t0 = now(); run('cargo', ['build', '-q', '--profile', profile, '--target-dir', targetDir, '-p', 'sim-run']); return secs(t0) }
const buildWasm = () => { const t0 = now(); run('cargo', ['build', '-q', '--profile', profile, '--target-dir', targetDir, '-p', 'wasm', '--target', W32]); return secs(t0) }
function seeds() {
  const t0 = now()
  const out = run(process.execPath, [join(root, 'probes', 'p2', 'lines.mjs'), wasmPath, '1', String(SEEDS), 'fold'], { cwd: root, stdio: ['ignore', 'pipe', 'pipe'] })
  const s = secs(t0)
  const lines = out.trim().split('\n')
  if (lines.length !== SEEDS) throw new Error(`the seeds gave ${lines.length} lines, not ${SEEDS}`)
  return { s, sha: sha(out), events: lines.reduce((n, l) => n + Number(l.split(' ')[1]), 0) }
}

// The seed lines of the clean code, from P2's kept list.
const kept = readFileSync(join(root, 'probes', 'p2', 'results', 'seeds-1-1000.txt'), 'utf8').split('\n').slice(0, SEEDS)
const keptSha = sha(kept.join('\n') + '\n')

// The edit, and its undo. `original` holds the file while the edit is in.
let original = null
function applyEdit() {
  const text = readFileSync(editPath, 'utf8')
  const at = text.indexOf(EDIT.before)
  if (at < 0 || text.indexOf(EDIT.before, at + 1) >= 0) throw new Error(`the canned edit does not apply: ${EDIT.file} must hold its line once`)
  original = text
  writeFileSync(editPath, text.slice(0, at) + EDIT.after + text.slice(at + EDIT.before.length))
}
function undo() {
  if (original === null) return
  writeFileSync(editPath, original)
  original = null
}
process.on('exit', undo)
for (const sig of ['SIGINT', 'SIGTERM', 'SIGHUP']) process.on(sig, () => { undo(); process.exit(130) })

function prepare() {
  rmSync(tree, { recursive: true, force: true })
  mkdirSync(tree, { recursive: true })
  for (const p of COPY) {
    const from = join(root, p)
    if (!existsSync(from)) continue
    cpSync(from, join(tree, p), { recursive: true, filter: (src) => !relative(root, src).split(sep).includes('target') })
  }
  const nativeS = buildNative()
  const wasmS = buildWasm()
  const clean = seeds()
  const ok = clean.sha === keptSha
  console.log(`prepared ${profile}: full builds ${nativeS} s native, ${wasmS} s WASM; clean seeds ${ok ? 'equal' : 'DIFFER FROM'} P2's kept list`)
  if (!ok) throw new Error(`the ${profile} build does not give P2's seed lines`)
}

function oneRun(n, counted) {
  const la = loadavg()
  const t0 = now()
  applyEdit()
  const editS = secs(t0)
  let row
  try {
    const nativeS = buildNative()
    const wasmS = buildWasm()
    const s = seeds()
    row = { kind: 'run', n, counted, loadavg: la, editS, nativeS, wasmS, seedsS: s.s, totalS: +(nativeS + wasmS + s.s).toFixed(3), editedSha: s.sha, events: s.events }
  } finally {
    undo()
  }
  // Not timed by the reading: the clean code built again. Kept for reference.
  row.undoNativeS = buildNative()
  row.undoWasmS = buildWasm()
  console.log(`${counted ? `run ${n}` : 'warm-up'}: native ${row.nativeS} s, WASM ${row.wasmS} s, seeds ${row.seedsS} s, in all ${row.totalS} s (load ${la.split(' ')[0]})`)
  return row
}

const spreadOf = (xs) => { const s = [...xs].sort((a, b) => a - b); const med = s.length % 2 ? s[s.length >> 1] : (s[s.length / 2 - 1] + s[s.length / 2]) / 2; return (s[s.length - 1] - s[0]) / med }

function series() {
  if (!existsSync(wasmPath) || !existsSync(editPath)) throw new Error(`run \`prepare ${profile}\` first`)
  const pristine = readFileSync(editPath, 'utf8')
  const rustc = run('rustc', ['--version']).trim()
  const lines = {}
  for (const [build, crates] of Object.entries(REBUILT)) {
    const out = run(process.execPath, [join(root, 'probes', 'count-lines.mjs'), 'crates', ...crates], { cwd: root })
    lines[build] = Object.fromEntries(out.trim().split('\n').map((l) => { const [k, v] = l.split('\t'); return [k, Number(v)] }))
  }
  const fixes = profile === 'release' ? [] : [`profile ${profile}`]
  const head = { kind: 'series', profile, fixes, date: new Date().toISOString(), rustc, node: process.version, cpu: cpus()[0]?.model, cores: cpus().length, edit: EDIT, rebuilt: REBUILT, lines, keptSha, seeds: SEEDS }
  const tmp = join(WORK, `${profile}.jsonl`)
  writeFileSync(tmp, JSON.stringify(head) + '\n')
  const rows = []
  const add = (r) => { rows.push(r); appendFileSync(tmp, JSON.stringify(r) + '\n') }

  add(oneRun(0, false))
  for (let n = 1; n <= FIRST; n++) add(oneRun(n, true))
  const spreads = Object.fromEntries(STEPS.map((k) => [k, +spreadOf(rows.filter((r) => r.counted).map((r) => r[k])).toFixed(3)]))
  const more = STEPS.some((k) => spreads[k] > SPREAD)
  console.log(`spread of the first ${FIRST}: ${STEPS.map((k) => `${k} ${(spreads[k] * 100).toFixed(1)} %`).join(', ')}${more ? `; over ${SPREAD * 100} %, ${MORE} more` : ''}`)
  if (more) for (let n = FIRST + 1; n <= FIRST + MORE; n++) add(oneRun(n, true))

  // The checks at the end: the edit was in every timed build, and it is gone.
  const edited = new Set(rows.map((r) => r.editedSha))
  const clean = seeds()
  const end = {
    kind: 'end',
    spreadsOfFirst: spreads,
    editedShaSame: edited.size === 1,
    editedDiffersFromKept: !edited.has(keptSha),
    undone: readFileSync(editPath, 'utf8') === pristine,
    cleanEqualsKept: clean.sha === keptSha,
  }
  add(end)
  const ok = end.editedShaSame && end.editedDiffersFromKept && end.undone && end.cleanEqualsKept
  console.log(`end: the edit ${end.editedDiffersFromKept && end.editedShaSame ? 'was in every timed build' : 'WAS NOT SEEN in every timed build'}; ${end.undone ? 'undone' : 'NOT UNDONE'}; the clean seeds ${end.cleanEqualsKept ? 'equal' : 'DIFFER FROM'} P2's kept list`)
  if (!ok) throw new Error('a check at the end failed; the result is not kept')
  if (QUICK) { console.log(`ok p3 try ${profile}: QUICK, nothing kept`); return }
  mkdirSync(join(here, 'results'), { recursive: true })
  copyFileSync(tmp, join(here, 'results', `${profile}.jsonl`))
  console.log(`ok p3 series ${profile}: results/${profile}.jsonl`)
}

try {
  if (cmd === 'prepare') prepare()
  else series()
} catch (e) {
  undo()
  console.error(`FAILED p3 ${cmd} ${profile}: ${e.message}`)
  process.exitCode = 1
}
