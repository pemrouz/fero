#!/usr/bin/env node
// The switch must not leak. Run: node tools/kernel-switch.mjs (it needs cargo; it builds nothing).
//
// The kernel's rule markers can be switched off one at a time in a test build: the kernel's feature
// `switch` turns on the `rule` crate's `switch`. A build that ships must never have it. This check reads
// the kernel's own graph, `cargo tree -p kernel -e normal,features`, with each package's features
// printed, and fails if any package in it has `switch` (or `switch-env`) on.
//
// Why this is a tool and not a test inside the kernel: a test there cannot assert `!kernel::SWITCHED`.
// Cargo unifies features over one build. A workspace-wide `cargo test` builds the kernel once for every
// member, so as soon as one member (the simulator) asks for the kernel's `switch`, the kernel in that run
// has it on, and such a test would fail there *(measured on a scratch copy where the simulator asks for
// `switch`: a test asserting `!kernel::SWITCHED` passed under `cargo test -p kernel` and failed under
// `cargo test -p kernel -p sim`)*. `cargo tree -p kernel` resolves the kernel's own graph alone, so a
// sibling's request does not reach it *(measured on a scratch workspace: a sibling turning `switch` on
// showed in `--workspace` and not in `-p kernel`)*.
//
// Why each package's features are read, and not only the edges: the root's own features are not drawn
// as edges. A `default = ["switch"]` in the kernel's manifest shows no `rule feature "switch"` line, only
// `[default,switch]` after the kernel and `[switch]` after `rule` *(measured on the same scratch workspace)*.
//
// The check can fail: it runs the same command again with `--features switch` and must see the switch
// there. It ends `ok kernel-switch` when all is well.
import path from 'node:path'
import { spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const SWITCH = new Set(['switch', 'switch-env'])

// The kernel's own graph: one entry per line that names a package, with the features on for it.
function graph(extra) {
  const args = ['tree', '-q', '-p', 'kernel', '-e', 'normal,features', '-f', '{p} [{f}]', ...extra]
  const r = spawnSync('cargo', args, { cwd: root, encoding: 'utf8' })
  if (r.error || r.status !== 0) {
    console.error(`FAILED kernel-switch: cargo ${args.join(' ')}\n${r.error ? r.error.message : r.stderr}`)
    process.exit(1)
  }
  const lines = r.stdout.split('\n').filter(l => l.trim())
  const packages = []
  const edges = []
  for (const line of lines) {
    const m = /([A-Za-z0-9_-]+) v\S+ \([^)]*\) \[([^\]]*)\]/.exec(line)
    if (m) packages.push({ name: m[1], features: m[2] ? m[2].split(',') : [] })
    const e = /([A-Za-z0-9_-]+) feature "([^"]+)"/.exec(line)
    if (e) edges.push({ name: e[1], feature: e[2] })
  }
  if (!packages.some(p => p.name === 'kernel')) {
    console.error(`FAILED kernel-switch: no kernel in the output of cargo ${args.join(' ')}\n${r.stdout}`)
    process.exit(1)
  }
  const switched = [
    ...packages.filter(p => p.features.some(f => SWITCH.has(f))).map(p => `${p.name} [${p.features.join(',')}]`),
    ...edges.filter(e => SWITCH.has(e.feature)).map(e => `${e.name} feature "${e.feature}"`),
  ]
  return { packages, switched: [...new Set(switched)] }
}

const plain = graph([])
if (plain.switched.length) {
  console.error(`FAILED kernel-switch: the kernel's own graph has the switch on:\n  ${plain.switched.join('\n  ')}`)
  process.exit(1)
}
const asked = graph(['--features', 'switch'])
if (!asked.switched.some(s => s.startsWith('rule '))) {
  console.error('FAILED kernel-switch: with `--features switch` the check does not see `rule`\'s switch, so it cannot fail')
  process.exit(1)
}
const names = [...new Set(plain.packages.map(p => p.name))].sort()
console.log(`ok kernel-switch: no switch in the kernel's own graph (${names.join(', ')}); asked for, it shows`)
