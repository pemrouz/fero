#!/usr/bin/env node
// The allow-list gate (spec/SHELL.md 5.4, gate 4; 1.1, "As built at H1"; V5-58).
//
//   node tools/crates-gate.mjs             check the repo; ends "ok crates-gate: ..."
//   node tools/crates-gate.mjs --selftest  plant each break in a small graph; each must fail,
//                                          each allowed form and the clean graph must pass
//                                          (CRATES_GATE_SHOW=1 prints what each break gave)
//
// What it holds, from `cargo metadata --locked` (it needs cargo; it builds nothing):
//   1. every outside crate (one with a source, not a path in the workspace) that `io` or `node`
//      reaches on the list's target (Linux x64, the one target slice 1b ships, SHELL 2.13), by
//      normal and build edges, is on spec/crates.json at its exact version, with the licence its
//      own manifest states, and that licence is allowed: an SPDX expression whose `OR` has one
//      allowed side and whose `AND` has every side allowed, a `WITH` naming an allowed exception;
//   2. a crate reached only with `io`'s feature `tls-timing` is listed for that feature, and a
//      crate listed for it is not reached without it (the timing build's crates never ship);
//   3. a listed crate that nothing reaches fails, so the list stays true;
//   4. no outside crate is reached from `io` or `node` by their tests' edges alone, and no other
//      crate of the workspace reaches one at all, on any target and by any edge (BUILD 2.4: no
//      outside crate in the kernel's crates).
// A crate that only another target reaches (`windows-sys` under a crate's Windows table) sits
// in Cargo.lock but is never built for a server, so it is not listed.
import fs from 'node:fs'
import path from 'node:path'
import { spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const FEATURE = 'tls-timing'

// Whether an SPDX licence expression is allowed. Throws on one it cannot read.
export function allowed(expr, ok, exceptions) {
  const toks = String(expr ?? '').replace(/\(/g, ' ( ').replace(/\)/g, ' ) ').split(/\s+/).filter(Boolean)
  if (!toks.length) throw new Error('no licence')
  let i = 0
  const word = t => t && !['AND', 'OR', 'WITH', '(', ')'].includes(t)
  const atom = () => {
    const t = toks[i++]
    if (t === '(') {
      const v = or()
      if (toks[i++] !== ')') throw new Error(`an unclosed bracket in "${expr}"`)
      return v
    }
    if (!word(t)) throw new Error(`"${expr}" cannot be read`)
    // The old form, `MIT/Apache-2.0`, means either.
    return t.split('/').some(x => ok.includes(x))
  }
  const withx = () => {
    let v = atom()
    if (toks[i] === 'WITH') {
      i++
      const ex = toks[i++]
      if (!word(ex)) throw new Error(`"${expr}" cannot be read`)
      v = v && exceptions.includes(ex)
    }
    return v
  }
  const and = () => {
    let v = withx()
    while (toks[i] === 'AND') { i++; const r = withx(); v = v && r }
    return v
  }
  const or = () => {
    let v = and()
    while (toks[i] === 'OR') { i++; const r = and(); v = v || r }
    return v
  }
  const v = or()
  if (i !== toks.length) throw new Error(`"${expr}" cannot be read`)
  return v
}

// A graph from `cargo metadata`: packages by id, and each id's edges with their kinds.
export function graphOf(meta) {
  const pkgs = new Map()
  for (const p of meta.packages) pkgs.set(p.id, { name: p.name, version: p.version, licence: p.license, outside: p.source !== null, features: Object.keys(p.features ?? {}) })
  const edges = new Map()
  for (const n of meta.resolve.nodes) {
    edges.set(n.id, n.deps.map(d => ({ to: d.pkg, kinds: d.dep_kinds.map(k => k.kind ?? 'normal') })))
  }
  return { pkgs, edges, members: meta.workspace_members }
}

// Every id reached from `from` by edges of these kinds, not walking past `stop`. A test edge
// counts only from `from` itself: a crate's tests' edges are never part of another's graph.
function reach(g, from, kinds, stop = new Set()) {
  const seen = new Set()
  const todo = [...from]
  while (todo.length) {
    const id = todo.pop()
    if (seen.has(id)) continue
    seen.add(id)
    const start = from.includes(id)
    if (stop.has(id) && !start) continue
    for (const e of g.edges.get(id) ?? []) if (e.kinds.some(k => kinds.includes(k) && (start || k !== 'dev'))) todo.push(e.to)
  }
  return seen
}

const SHIP = ['normal', 'build']
const ANY = ['normal', 'build', 'dev']

// The breaks, given the list and three graphs: every target and every feature (`all`), the
// list's target without the feature (`plain`), and with it (`timing`, or null when `io` has no
// such feature).
export function check(list, all, plain, timing) {
  const bad = []
  const outside = (g, ids) => [...ids].filter(id => g.pkgs.get(id)?.outside)
  const show = (g, id) => { const p = g.pkgs.get(id); return `${p.name} ${p.version}` }
  const roots = all.members.filter(id => list.roots.includes(all.pkgs.get(id)?.name))
  if (!roots.length) bad.push(`none of ${list.roots.join(', ')} is in the workspace`)
  const rootSet = new Set(roots)

  // 4: the other crates of the workspace reach no outside crate; the roots' tests add none.
  for (const m of all.members) {
    if (rootSet.has(m)) continue
    for (const id of outside(all, reach(all, [m], ANY, rootSet))) bad.push(`${all.pkgs.get(m).name} reaches the outside crate ${show(all, id)} (only io and node may)`)
  }
  const shipAll = new Set(reach(all, roots, SHIP))
  for (const id of outside(all, reach(all, roots, ANY))) if (!shipAll.has(id)) bad.push(`${show(all, id)} is reached by the tests of io or node alone`)

  // 1 and 2: each reached crate is listed, at its version, with its licence, allowed.
  const entry = p => list.crates.find(c => c.name === p.name && c.version === p.version)
  const judge = (p, why) => {
    const c = list.crates.find(c => c.name === p.name)
    const e = entry(p)
    if (!c) { bad.push(`${p.name} ${p.version} (${p.licence}) is not on the list; ${why}`); return null }
    if (!e) { bad.push(`${p.name} is listed at ${list.crates.filter(c => c.name === p.name).map(c => c.version).join(', ')}, and ${p.version} is reached`); return null }
    if (e.licence !== p.licence) bad.push(`${p.name} ${p.version}: listed as "${e.licence}", its manifest says "${p.licence}"`)
    return e
  }
  const reachedPlain = outside(plain, reach(plain, plain.members.filter(id => list.roots.includes(plain.pkgs.get(id)?.name)), SHIP))
  const seen = new Set()
  for (const id of reachedPlain) {
    const p = plain.pkgs.get(id)
    seen.add(`${p.name}@${p.version}`)
    const e = judge(p, 'it ships')
    if (e && e.for !== 'io') bad.push(`${p.name} ${p.version} is listed for ${e.for}, and it is reached without that feature`)
  }
  if (timing) {
    const reachedTiming = outside(timing, reach(timing, timing.members.filter(id => list.roots.includes(timing.pkgs.get(id)?.name)), SHIP))
    for (const id of reachedTiming) {
      const p = timing.pkgs.get(id)
      if (seen.has(`${p.name}@${p.version}`)) continue
      seen.add(`${p.name}@${p.version}`)
      const e = judge(p, `it comes with ${FEATURE}`)
      if (e && e.for !== FEATURE) bad.push(`${p.name} ${p.version} comes only with ${FEATURE}, and is listed for ${e.for}`)
    }
  }

  // 3, and each entry's own form.
  const names = new Set()
  for (const c of list.crates) {
    const key = `${c.name}@${c.version}`
    if (names.has(key)) bad.push(`${c.name} ${c.version} is listed twice`)
    names.add(key)
    if (!seen.has(key)) bad.push(`${c.name} ${c.version} is listed, and nothing reaches it`)
    if (!['io', FEATURE].includes(c.for)) bad.push(`${c.name}: "for" is "${c.for}", not io or ${FEATURE}`)
    if (typeof c.why !== 'string' || !c.why.trim()) bad.push(`${c.name}: no "why"`)
    try {
      if (!allowed(c.licence, list.allowed, list.exceptions)) bad.push(`${c.name} ${c.version}: the licence "${c.licence}" is not allowed`)
    } catch (e) { bad.push(`${c.name} ${c.version}: ${e.message}`) }
  }
  return { bad, shipped: [...seen].sort() }
}

function metadata(extra) {
  const args = ['metadata', '--format-version', '1', '--locked', ...extra]
  const r = spawnSync('cargo', args, { cwd: root, encoding: 'utf8', maxBuffer: 1 << 28 })
  if (r.error || r.status !== 0) {
    console.error(`FAILED crates-gate: cargo ${args.join(' ')}\n${r.error ? r.error.message : r.stderr}`)
    process.exit(1)
  }
  return graphOf(JSON.parse(r.stdout))
}

function run() {
  const list = JSON.parse(fs.readFileSync(path.join(root, 'spec', 'crates.json'), 'utf8'))
  const all = metadata(['--all-features'])
  const plain = metadata(['--filter-platform', list.target])
  const io = [...all.pkgs.values()].find(p => p.name === 'io' && !p.outside)
  const timing = io?.features.includes(FEATURE) ? metadata(['--filter-platform', list.target, '--features', `io/${FEATURE}`]) : null
  const { bad, shipped } = check(list, all, plain, timing)
  if (bad.length) {
    console.error(`FAILED crates-gate: ${bad.length} break${bad.length === 1 ? '' : 's'}:\n  ${bad.join('\n  ')}`)
    process.exit(1)
  }
  const timed = list.crates.filter(c => c.for === FEATURE).length
  console.log(`ok crates-gate: ${shipped.length} outside crates reach io and node on ${list.target}, each listed at its version with an allowed licence (${shipped.join(', ')}); ${timed} under ${FEATURE}; no other crate reaches one`)
}

// --selftest: a small graph, the clean form, then one break at a time.
function selftest() {
  const reg = (n, v) => `registry+x#${n}@${v}`
  const ws = n => `path+file:///w/${n}#0.0.0`
  const base = () => ({
    packages: [
      ...['io', 'kernel', 'wire'].map(n => ({ id: ws(n), name: n, version: '0.0.0', license: 'Apache-2.0', source: null, features: n === 'io' ? { [FEATURE]: [] } : {} })),
      { id: reg('nix', '1.0.0'), name: 'nix', version: '1.0.0', license: 'MIT', source: 'registry' },
      { id: reg('libc', '0.2.0'), name: 'libc', version: '0.2.0', license: 'MIT OR Apache-2.0', source: 'registry' },
      { id: reg('aliases', '0.1.0'), name: 'aliases', version: '0.1.0', license: 'MIT', source: 'registry' },
      { id: reg('winsys', '0.1.0'), name: 'winsys', version: '0.1.0', license: 'GPL-3.0', source: 'registry' },
      { id: reg('tls', '0.2.0'), name: 'tls', version: '0.2.0', license: 'Apache-2.0 OR ISC OR MIT', source: 'registry' },
      { id: reg('testkit', '1.0.0'), name: 'testkit', version: '1.0.0', license: 'MIT', source: 'registry' },
    ],
    workspace_members: ['io', 'kernel', 'wire'].map(ws),
    resolve: { nodes: [
      { id: ws('io'), deps: [{ pkg: reg('nix', '1.0.0'), dep_kinds: [{ kind: null }] }, { pkg: ws('kernel'), dep_kinds: [{ kind: null }] }] },
      { id: ws('kernel'), deps: [{ pkg: ws('wire'), dep_kinds: [{ kind: null }] }] },
      { id: ws('wire'), deps: [] },
      { id: reg('nix', '1.0.0'), deps: [{ pkg: reg('libc', '0.2.0'), dep_kinds: [{ kind: null }] }, { pkg: reg('aliases', '0.1.0'), dep_kinds: [{ kind: 'build' }] }] },
      { id: reg('libc', '0.2.0'), deps: [] },
      { id: reg('aliases', '0.1.0'), deps: [] },
      { id: reg('winsys', '0.1.0'), deps: [] },
      { id: reg('tls', '0.2.0'), deps: [] },
      { id: reg('testkit', '1.0.0'), deps: [] },
    ] },
  })
  const list = () => ({
    target: 'x', roots: ['io', 'node'], allowed: ['MIT', 'Apache-2.0', 'ISC'], exceptions: ['LLVM-exception'],
    crates: [
      { name: 'nix', version: '1.0.0', licence: 'MIT', for: 'io', why: 'w' },
      { name: 'libc', version: '0.2.0', licence: 'MIT OR Apache-2.0', for: 'io', why: 'w' },
      { name: 'aliases', version: '0.1.0', licence: 'MIT', for: 'io', why: 'w' },
      { name: 'tls', version: '0.2.0', licence: 'Apache-2.0 OR ISC OR MIT', for: FEATURE, why: 'w' },
    ],
  })
  const node = (m, id) => m.resolve.nodes.find(n => n.id === id)
  const edge = (m, from, to, kind = null) => node(m, from).deps.push({ pkg: to, dep_kinds: [{ kind }] })
  // all: every target and feature, winsys under nix for Windows; plain: Linux, without them;
  // timing: Linux with the feature, io -> tls.
  const graphs = (m, edit = {}) => {
    const all = structuredClone(m)
    edge(all, reg('nix', '1.0.0'), reg('winsys', '0.1.0'))
    edge(all, ws('io'), reg('tls', '0.2.0'))
    const plain = structuredClone(m)
    const timing = structuredClone(m)
    edge(timing, ws('io'), reg('tls', '0.2.0'))
    for (const [k, f] of Object.entries(edit)) f({ all, plain, timing }[k])
    return [graphOf(all), graphOf(plain), graphOf(timing)]
  }
  const runCase = (l, gs) => check(l, ...gs).bad
  const cases = [
    ['a reached crate not listed', l => { l.crates = l.crates.filter(c => c.name !== 'libc') }, {}],
    ['a build-time crate not listed', l => { l.crates = l.crates.filter(c => c.name !== 'aliases') }, {}],
    ['another version reached', l => { l.crates[1].version = '0.2.1' }, {}],
    ['a licence that is not the manifest\'s', l => { l.crates[0].licence = 'Apache-2.0' }, {}],
    ['a licence not allowed', l => { l.allowed = ['Apache-2.0', 'ISC'] }, {}],
    ['an AND with a side not allowed', l => { l.crates[0].licence = 'MIT AND GPL-3.0' }, { plain: m => { m.packages.find(p => p.name === 'nix').license = 'MIT AND GPL-3.0' }, timing: m => { m.packages.find(p => p.name === 'nix').license = 'MIT AND GPL-3.0' } }],
    ['an exception not allowed', l => { l.crates[0].licence = 'Apache-2.0 WITH Other-exception' }, { plain: m => { m.packages.find(p => p.name === 'nix').license = 'Apache-2.0 WITH Other-exception' }, timing: m => { m.packages.find(p => p.name === 'nix').license = 'Apache-2.0 WITH Other-exception' } }],
    ['a licence that cannot be read', l => { l.crates[0].licence = 'MIT OR' }, { plain: m => { m.packages.find(p => p.name === 'nix').license = 'MIT OR' }, timing: m => { m.packages.find(p => p.name === 'nix').license = 'MIT OR' } }],
    ['the timing crate reached without the feature', l => l, { plain: m => edge(m, ws('io'), reg('tls', '0.2.0')) }],
    ['a crate of the feature listed for io', l => { l.crates[3].for = 'io' }, {}],
    ['a listed crate nothing reaches', l => { l.crates.push({ name: 'old', version: '1.0.0', licence: 'MIT', for: 'io', why: 'w' }) }, {}],
    ['a crate listed twice', l => { l.crates.push({ ...l.crates[0] }) }, {}],
    ['an entry with no why', l => { delete l.crates[0].why }, {}],
    ['the kernel reaches an outside crate', l => l, { all: m => edge(m, ws('kernel'), reg('libc', '0.2.0')) }],
    ['wire reaches one for its tests', l => l, { all: m => edge(m, ws('wire'), reg('libc', '0.2.0'), 'dev') }],
    ['io reaches one by its tests alone', l => l, { all: m => edge(m, ws('io'), reg('testkit', '1.0.0'), 'dev') }],
  ]
  const lets = [
    ['the clean graph', l => l, {}],
    ['an OR with one side allowed', l => { l.crates[0].licence = 'MIT OR GPL-3.0' }, { plain: m => { m.packages.find(p => p.name === 'nix').license = 'MIT OR GPL-3.0' }, timing: m => { m.packages.find(p => p.name === 'nix').license = 'MIT OR GPL-3.0' } }],
    ['an allowed exception and brackets', l => { l.crates[0].licence = '(Apache-2.0 WITH LLVM-exception) OR MIT' }, { plain: m => { m.packages.find(p => p.name === 'nix').license = '(Apache-2.0 WITH LLVM-exception) OR MIT' }, timing: m => { m.packages.find(p => p.name === 'nix').license = '(Apache-2.0 WITH LLVM-exception) OR MIT' } }],
    ['the old slash form', l => { l.crates[1].licence = 'MIT/Apache-2.0' }, { plain: m => { m.packages.find(p => p.name === 'libc').license = 'MIT/Apache-2.0' }, timing: m => { m.packages.find(p => p.name === 'libc').license = 'MIT/Apache-2.0' } }],
  ]
  const missed = []
  for (const [name, editList, editGraphs] of cases) {
    const l = list(); editList(l)
    const bad = runCase(l, graphs(base(), editGraphs))
    if (!bad.length) missed.push(`not caught: ${name}`)
    if (process.env.CRATES_GATE_SHOW) console.log(`${name}: ${bad.join("; ")}`)
  }
  for (const [name, editList, editGraphs] of lets) {
    const l = list(); editList(l)
    const bad = runCase(l, graphs(base(), editGraphs))
    if (bad.length) missed.push(`refused, and it is allowed: ${name}: ${bad.join('; ')}`)
  }
  // With no feature in io, its crates are not reached, so listing one fails.
  if (!check(list(), ...graphs(base()).slice(0, 2), null).bad.some(b => b.includes('nothing reaches'))) missed.push('not caught: a feature crate listed with no feature to reach it')
  if (missed.length) {
    console.log(`FAILED crates-gate --selftest:\n  ${missed.join('\n  ')}`)
    return 1
  }
  console.log(`ok crates-gate --selftest: ${cases.length + 1} breaks, each caught; ${lets.length} allowed forms pass`)
  return 0
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  if (process.argv.includes('--selftest')) process.exit(selftest())
  run()
}
