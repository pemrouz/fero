#!/usr/bin/env node
// Every gate, in one place. This table is the list: a new gate is a row here, not a paragraph on a page.
//
//   node tools/gates.mjs              the quick set, on every commit
//   node tools/gates.mjs --full       the quick and the full set, before a tip is named for merging
//   node tools/gates.mjs --nightly    every gate but the timed ones: hours, on a box of its own
//   node tools/gates.mjs --only a,b   the gates named, whatever their set
//   node tools/gates.mjs --list       the table
//   node tools/gates.mjs --out <dir>  where each gate's whole output goes (target/gates unless given)
//
// A gate is green when its command exits 0 and, where the row says so, a line of its output starts with
// `ends` (or matches it). Rows that need cargo's target folder run one after another (cargo locks it
// and uses every core); the rest run beside them, one for each processor but one. Timed gates (`timed`)
// run alone, only by name: they need a quiet box. The full set needs DATA_DIR (or ../data) at
// tools/data.mjs's pin, linked by that tool.
//
// It ends `ok gates: <n> green` or `FAILED gates: <names>`.
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { spawn } from 'node:child_process'
import { fileURLToPath } from 'node:url'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
/** Some configurations of the world, 200 seeds each, each seed's line the kept one (world/sweep/). */
const kept = (threads, configs, name = 'kept') => `node world/sweep.ts --kept --threads ${threads} --configs ${configs} --seeds 1..200 --jobs 3 --out target/world/${name}-${threads}`
const FIRST = 'base,methods,lapse,disk,crash,two', REST = 'solo,derive,behind,cut,cut-one,churn,text-key'
/** `grow`, `short`, `quiet`, `directory`, `pace`, `reads`, `checked`, `judge`, `grouped`, `past` and `derive-rows`, the worlds of growth, a full disk, quiet groups, the soft directory, slow readers, fresh ones, an app's check, every kind of write, rooms, the past and a deriver's rows (spec/HEAL.md 5.1, spec/SURFACE.md 5.1, spec/READS.md, spec/RULES.md, spec/GROUPED.md, spec/PAST.md, server/derive/DESIGN.md), 200 seeds green: their lines are not kept yet. */
const green = (config, threads) => `node world/sweep.ts --threads ${threads} --configs ${config} --seeds 1..200 --jobs 3 --out target/world/${config}-${threads}`
/** The root several servers share, and saved rows to a copy far behind (spec/DISK.md 5.1, 5.2). */
const disk = (config, threads) => `node world/run.ts --config ${config} --seeds 1..200 --threads ${threads}`
/** `io`'s form (spec/HEAL.md 2.1): each Node given only the disk ids its dir keeps; `wipe` red only at its end, by `finish` or `voters` (2), while Node does not heal (5.1). */
const ioForm = (threads) => ['base', 'crash', 'quiet', 'wipe']
  .map((c) => `cargo run -q --release -p sim-run -- full ${c} 1 200 --threads ${threads} --form io --every off${c === 'wipe' ? " --may-fail 'finish,voters: at the end'" : ''}`)
  .join(' && ')
/** The TypeScript tests `glob` names; with `bound`, a test that runs past it, in ms, is red. */
const tsTests = (glob, bound) => `node --test${bound === undefined ? '' : ` --test-timeout=${bound}`} --experimental-strip-types '${glob}'`

/** set: quick, full, nightly or timed. cargo: takes the target folder. ends: how a line of the output starts. */
const GATES = [
  // The pages and the tools' walls: a second or two each.
  { id: 'ledger', set: 'quick', run: 'node tools/ledger-gate.mjs', ends: 'ok ledger-gate' },
  { id: 'rule-scan', set: 'quick', run: 'node tools/rule-scan.mjs', ends: 'ok rule-scan' },
  { id: 'tidy', set: 'quick', run: 'node tools/tidy.mjs', ends: 'ok tidy' },
  { id: 'line-check', set: 'quick', run: 'node tools/line-check.mjs', ends: 'ok line-check' },
  { id: 'walls', set: 'quick', run: 'node tools/walls.mjs', ends: 'ok walls' },
  { id: 'clock-lint', set: 'quick', run: 'node tools/clock-lint.mjs', ends: 'ok clock-lint' },
  { id: 'kernel-switch', set: 'quick', run: 'node tools/kernel-switch.mjs', ends: 'ok kernel-switch' },
  { id: 'crates', set: 'quick', run: 'node tools/crates-gate.mjs', ends: 'ok crates-gate' },
  { id: 'typecheck', set: 'quick', run: 'node tools/typecheck.mjs client server cli debug world examples perf/addon types', ends: 'ok typecheck' },
  // Rust.
  { id: 'fmt', set: 'quick', run: 'cargo fmt --check' },
  { id: 'source-rules', set: 'quick', cargo: true, run: 'cargo test -q --release --test rules' },
  { id: 'clippy', set: 'quick', cargo: true, run: 'cargo clippy -q --workspace --all-targets -- -D warnings' },
  { id: 'clippy-kernel', set: 'full', cargo: true, run: 'cargo clippy -q -p kernel -- -D warnings && cargo clippy -q -p kernel --features switch -- -D warnings && cargo clippy -q -p kernel --all-targets -- -D warnings' },
  { id: 'test', set: 'full', cargo: true, run: 'cargo test -q --release --no-fail-fast' },
  { id: 'test-kernel', set: 'full', cargo: true, run: 'cargo test -q --release -p kernel' },
  { id: 'alloc', set: 'full', cargo: true, run: 'cargo test -q --release -p kernel --features switch,tally --test alloc --test members_room --test rooms' },
  // flow's tables with its check that a seal passes over no subscription with work, as the world builds it.
  { id: 'flow-tally', set: 'full', cargo: true, run: 'cargo test -q --release -p flow --features tally' },
  { id: 'raft', set: 'full', cargo: true, run: 'cargo run -q --release -p raft-harness --bin raft-datadriven', ends: 'ok raft: 41 of 41 etcd files' },
  // The simulator, native and as WASM.
  { id: 'wasm', set: 'full', cargo: true, run: 'sh crates/wasm/compare.sh', ends: 'ok wasm compare' },
  { id: 'wasm-trap', set: 'full', cargo: true, run: 'sh crates/wasm/compare.sh trap', ends: 'ok wasm compare trap' },
  { id: 'wasm-solo', set: 'full', cargo: true, run: 'cargo clippy -q --no-deps -p wasm --no-default-features --features solo --target wasm32-unknown-unknown -- -D warnings && sh crates/wasm/solo.sh' },
  { id: 'wasm-full', set: 'full', cargo: true, run: 'sh crates/wasm/full-compare.sh', ends: 'ok wasm full compare' },
  // TypeScript, and the test world. The world's and the server's tests build their Rust halves by cargo.
  // A client test that hangs is red at 30 s, and never holds the gate.
  { id: 'ts-client', set: 'quick', run: tsTests('client/test/*.test.ts', 30000) },
  { id: 'ts-derive', set: 'quick', run: tsTests('server/derive/test/*.test.ts') },
  { id: 'bite', set: 'full', run: 'node tools/bite.mjs', ends: 'ok bite' },
  { id: 'ts-server', set: 'full', cargo: true, run: tsTests('server/test/*.test.ts') },
  { id: 'ts-cli', set: 'full', cargo: true, run: tsTests('cli/test/*.test.ts') },
  { id: 'ts-debug', set: 'full', cargo: true, run: tsTests('debug/test/*.test.ts') },
  { id: 'ts-world', set: 'full', cargo: true, run: tsTests('world/**/*.test.ts') },
  { id: 'world-group', set: 'full', cargo: true, run: kept('group', FIRST), ends: 'ok sweep' },
  { id: 'world-one', set: 'full', cargo: true, run: kept('one', FIRST), ends: 'ok sweep' },
  { id: 'world-grow-group', set: 'full', cargo: true, run: green('grow', 'group'), ends: 'ok sweep' },
  { id: 'world-grow-one', set: 'full', cargo: true, run: green('grow', 'one'), ends: 'ok sweep' },
  { id: 'world-short-group', set: 'full', cargo: true, run: green('short', 'group'), ends: 'ok sweep' },
  { id: 'world-short-one', set: 'full', cargo: true, run: green('short', 'one'), ends: 'ok sweep' },
  { id: 'world-quiet-group', set: 'full', cargo: true, run: green('quiet', 'group'), ends: 'ok sweep' },
  { id: 'world-quiet-one', set: 'full', cargo: true, run: green('quiet', 'one'), ends: 'ok sweep' },
  { id: 'world-pace-group', set: 'full', cargo: true, run: green('pace', 'group'), ends: 'ok sweep' },
  { id: 'world-pace-one', set: 'full', cargo: true, run: green('pace', 'one'), ends: 'ok sweep' },
  { id: 'world-log-group', set: 'full', cargo: true, run: kept('group', 'log', 'log'), ends: 'ok sweep' },
  { id: 'world-log-one', set: 'full', cargo: true, run: kept('one', 'log', 'log'), ends: 'ok sweep' },
  { id: 'world-reads-group', set: 'full', cargo: true, run: green('reads', 'group'), ends: 'ok sweep' },
  { id: 'world-reads-one', set: 'full', cargo: true, run: green('reads', 'one'), ends: 'ok sweep' },
  { id: 'world-shared-root-group', set: 'full', cargo: true, run: disk('shared-root', 'group'), ends: 'ok world: shared-root' },
  { id: 'world-shared-root-one', set: 'full', cargo: true, run: disk('shared-root', 'one'), ends: 'ok world: shared-root' },
  { id: 'world-far-group', set: 'full', cargo: true, run: disk('far', 'group'), ends: 'ok world: far' },
  { id: 'world-far-one', set: 'full', cargo: true, run: disk('far', 'one'), ends: 'ok world: far' },
  { id: 'world-checked-group', set: 'full', cargo: true, run: green('checked', 'group'), ends: 'ok sweep' },
  { id: 'world-checked-one', set: 'full', cargo: true, run: green('checked', 'one'), ends: 'ok sweep' },
  { id: 'world-judge-group', set: 'full', cargo: true, run: green('judge', 'group'), ends: 'ok sweep' },
  { id: 'world-judge-one', set: 'full', cargo: true, run: green('judge', 'one'), ends: 'ok sweep' },
  { id: 'world-grouped-group', set: 'full', cargo: true, run: green('grouped', 'group'), ends: 'ok sweep' },
  { id: 'world-grouped-one', set: 'full', cargo: true, run: green('grouped', 'one'), ends: 'ok sweep' },
  { id: 'world-past-group', set: 'full', cargo: true, run: green('past', 'group'), ends: 'ok sweep' },
  { id: 'world-past-one', set: 'full', cargo: true, run: green('past', 'one'), ends: 'ok sweep' },
  { id: 'world-derive-rows-group', set: 'full', cargo: true, run: green('derive-rows', 'group'), ends: 'ok sweep' },
  { id: 'world-derive-rows-one', set: 'full', cargo: true, run: green('derive-rows', 'one'), ends: 'ok sweep' },
  { id: 'world-io-group', set: 'full', cargo: true, run: ioForm('group'), ends: 'ok full wipe: 200 seeds' },
  { id: 'world-io-one', set: 'full', cargo: true, run: ioForm('one'), ends: 'ok full wipe: 200 seeds' },
  { id: 'world-directory-group', set: 'full', cargo: true, run: green('directory', 'group'), ends: 'ok sweep' },
  { id: 'world-directory-one', set: 'full', cargo: true, run: green('directory', 'one'), ends: 'ok sweep' },
  { id: 'world-again', set: 'full', cargo: true, run: 'node world/run.ts --again --config base --seeds 1..20', ends: /^ok world: .*, again$/m },
  { id: 'codec-guard', set: 'full', cargo: true, run: 'node world/guard.ts', ends: 'ok codec guard' },
  { id: 'codec-guard-plants', set: 'full', cargo: true, run: 'node world/guard.ts --plants', ends: 'ok codec guard plants' },
  { id: 'pack', set: 'full', cargo: true, run: 'node tools/pack.mjs --test --world "$(sh crates/wasm/solo.sh)"', ends: 'ok pack' },
  ...['gate-selftest.mjs', ...['tidy', 'line-check', 'walls', 'clock-lint', 'crates-gate', 'pack'].map((t) => `${t}.mjs --selftest`)]
    .map((run) => ({ id: `${run.split('.')[0].replace('-selftest', '')}-selftest`, set: 'full', run: `node tools/${run}` })),
  { id: 'examples', set: 'full', cargo: true, run: 'cargo build -q --release -p node && FERO_SOLO="$(sh crates/wasm/solo.sh)" node examples/all.ts', ends: 'ok examples' },
  // The timed pins' own checks: their readers, what ships only in a timed build, and the addon's rows run short.
  { id: 'laptop-check', set: 'full', run: 'sh perf/laptop/check.sh', ends: 'ok laptop-check' },
  { id: 'pins-selftest', set: 'full', run: 'sh perf/pins/selftest.sh', ends: 'ok pins selftest' },
  { id: 'bench-build', set: 'full', cargo: true, run: 'cargo check -q --release --manifest-path perf/kernel-vs-best/Cargo.toml' },
  { id: 'bench-selftest', set: 'full', run: 'node perf/kernel-vs-best/plants.mjs selftest', ends: 'ok plants selftest' },
  { id: 'node-pins', set: 'full', cargo: true, run: 'cargo build -q --release -p node --features pins --target-dir target/pins' },
  { id: 'addon-short', set: 'full', cargo: true, run: 'ADDON_SHORT=1 sh perf/addon/run.sh p4-real', ends: /^p4-real sum: p99 with the wake /m },
  { id: 'io-pins', set: 'full', cargo: true, run: 'cargo test -q --release -p io --features pins --test line --target-dir target/pins' },
  // The rest of the world's configurations, and each check shown to catch the mistake it is for.
  { id: 'world-rest-group', set: 'nightly', cargo: true, run: kept('group', REST, 'rest'), ends: 'ok sweep' },
  { id: 'world-rest-one', set: 'nightly', cargo: true, run: kept('one', REST, 'rest'), ends: 'ok sweep' },
  { id: 'world-plants', set: 'nightly', cargo: true, run: 'node world/tally.ts --page client', ends: 'ok tally client' },
  { id: 'tally', set: 'nightly', cargo: true, run: 'node world/tally.ts --tables', ends: 'ok tally' },
  { id: 'bench-plants', set: 'nightly', cargo: true, run: 'node perf/kernel-vs-best/plants.mjs', ends: 'ok plants' },
  { id: 'links-tls', set: 'nightly', cargo: true, run: 'cargo test -q --release -p io --features tls-timing --test links' },
  // Timed: a quiet box, by name.
  { id: 'kernel-vs-best', set: 'timed', cargo: true, run: 'sh perf/kernel-vs-best/run.sh' },
]

const args = process.argv.slice(2)
const has = (f) => args.includes(f)
const value = (f) => (has(f) ? args[args.indexOf(f) + 1] : undefined)
if (has('--list')) {
  for (const g of GATES) console.log(`${g.id.padEnd(22)}${g.set.padEnd(9)}${g.run}${g.ends ? `   (a line ${g.ends instanceof RegExp ? g.ends : `"${g.ends}..."`})` : ''}`)
  process.exit(0)
}
const only = value('--only')?.split(',')
for (const id of only ?? []) if (!GATES.some((g) => g.id === id)) { console.log(`FAILED gates: no gate named ${id}`); process.exit(1) }
const sets = ['quick', ...(has('--full') || has('--nightly') ? ['full'] : []), ...(has('--nightly') ? ['nightly'] : [])]
const chosen = GATES.filter((g) => (only ? only.includes(g.id) : sets.includes(g.set)))
const out = path.resolve(root, value('--out') ?? 'target/gates')
fs.mkdirSync(out, { recursive: true })

const red = []
const runGate = (g) => new Promise((done) => {
  const start = Date.now()
  const log = path.join(out, `${g.id}.txt`)
  const fd = fs.openSync(log, 'w')
  const child = spawn('sh', ['-c', g.run], { cwd: root, stdio: ['ignore', fd, fd] })
  child.on('close', (code) => {
    fs.closeSync(fd)
    const text = fs.readFileSync(log, 'utf8')
    const ok = code === 0 && (!g.ends || (g.ends instanceof RegExp ? g.ends.test(text) : `\n${text}`.includes(`\n${g.ends}`)))
    if (!ok) red.push(g.id)
    const last = text.trimEnd().split('\n').at(-1) ?? ''
    const secs = `${((Date.now() - start) / 1000).toFixed(0)} s`
    console.log(`${ok ? 'ok  ' : 'FAIL'} ${g.id.padEnd(22)}${secs.padStart(6)}  ${ok ? '' : `${log}  `}${last.slice(0, 100)}`)
    done()
  })
})
const lane = async (queue) => { while (queue.length) await runGate(queue.shift()) }
const light = chosen.filter((g) => !g.cargo), heavy = chosen.filter((g) => g.cargo)
await Promise.all([lane(heavy), ...Array.from({ length: Math.max(2, os.availableParallelism() - 1) }, () => lane(light))])
console.log(red.length ? `FAILED gates: ${red.join(', ')}` : `ok gates: ${chosen.length} green`)
process.exit(red.length ? 1 : 0)
