#!/usr/bin/env node
// The line check (server/DESIGN.md 5, gate 13): `server/line.ts`'s calls are SHAPES 10.1's.
//
//   node tools/line-check.mjs              check the repo; ends "ok line-check: ..."
//   node tools/line-check.mjs --selftest   plant each kind of mismatch in a copy of the two texts;
//                                          every plant must fail the check, the real texts pass
//
// Why: SHAPES 10.1 says the list of calls is short and lives in one checked file, and adding a
// call fails the build until a layer page names it. The file is server/line.ts, its interface
// `Line`; the page is SHAPES 10.1's table.
//
// How: each method of `Line` has, in the comment just above it, `// N: <the call's name in
// 10.1>:`. The check holds that every method has one such tag; that each tag's number is a row
// of 10.1's table and its name that row's; that every row is a method, but the calls that wait
// for a later slice (DEFERRED, each with its reason); and that no method's name is used twice.
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const SHAPES = 'spec/SHAPES.md'
const LINE = 'server/line.ts'

// Calls of 10.1 that `Line` leaves out for now, each with why.
const DEFERRED = new Map([[4, 'read health comes in slice 1b with the threads (SHAPES question 25)']])

// SHAPES 10.1's calls: number -> name, from its table.
export function shapesCalls(text) {
  const from = text.indexOf('### 10.1 ')
  if (from < 0) return { calls: new Map(), problems: [`${SHAPES}: no section 10.1`] }
  const end = text.indexOf('\n### ', from + 1)
  const calls = new Map()
  const problems = []
  for (const row of text.slice(from, end < 0 ? undefined : end).split('\n')) {
    const m = /^\|\s*(\d+)\s*\|\s*([^|]*?)\s*\|/.exec(row)
    if (!m) continue
    const n = Number(m[1])
    if (calls.has(n)) problems.push(`${SHAPES} 10.1: call ${n} is in the table twice`)
    calls.set(n, m[2].toLowerCase())
  }
  if (!calls.size) problems.push(`${SHAPES} 10.1: no table of calls`)
  return { calls, problems }
}

// `Line`'s methods, each with its tag: [{ name, line, n, said }].
export function lineMethods(text) {
  const start = /^export interface Line \{$/m.exec(text)
  if (!start) return { methods: [], problems: [`${LINE}: no \`export interface Line {\``] }
  const lines = text.slice(start.index).split('\n')
  const at = text.slice(0, start.index).split('\n').length
  const methods = []
  const problems = []
  let tags = []
  for (let k = 1; k < lines.length; k++) {
    const l = lines[k].trim()
    if (l === '}') break
    const tag = /^\/\/\s*(\d+):\s*(.*)$/.exec(l)
    if (tag) { tags.push({ n: Number(tag[1]), said: tag[2].toLowerCase() }); continue }
    if (l.startsWith('//') || l === '') continue
    const m = /^([A-Za-z_$][\w$]*)\s*\??\s*\(/.exec(l)
    if (!m) { problems.push(`${LINE}:${at + k}: not a method of \`Line\`: ${l}`); tags = []; continue }
    if (tags.length !== 1) problems.push(`${LINE}:${at + k}: \`${m[1]}\` has ${tags.length} tags \`// N: <call>:\` above it, not 1`)
    methods.push({ name: m[1], line: at + k, ...(tags[0] ?? { n: NaN, said: '' }) })
    tags = []
  }
  return { methods, problems }
}

// The check over the two texts: a list of problems, empty when they agree.
export function check(shapesText, lineText) {
  const { calls, problems } = shapesCalls(shapesText)
  const got = lineMethods(lineText)
  problems.push(...got.problems)
  const seen = new Set()
  const names = new Set()
  for (const m of got.methods) {
    if (names.has(m.name)) problems.push(`${LINE}:${m.line}: \`${m.name}\` is a method twice`)
    names.add(m.name)
    if (Number.isNaN(m.n)) continue
    seen.add(m.n)
    const name = calls.get(m.n)
    if (name === undefined) problems.push(`${LINE}:${m.line}: \`${m.name}\` is call ${m.n}, which SHAPES 10.1 does not give`)
    else if (!m.said.startsWith(`${name}:`)) problems.push(`${LINE}:${m.line}: \`${m.name}\`'s tag names call ${m.n} "${m.said.split(':')[0]}", but SHAPES 10.1 names it "${name}"`)
    if (DEFERRED.has(m.n)) problems.push(`${LINE}:${m.line}: call ${m.n} is deferred (${DEFERRED.get(m.n)}); take it out of DEFERRED in tools/line-check.mjs`)
  }
  for (const [n, name] of calls) {
    if (!seen.has(n) && !DEFERRED.has(n)) problems.push(`SHAPES 10.1 call ${n}, "${name}", is no method of \`Line\` in ${LINE}`)
  }
  for (const n of DEFERRED.keys()) if (!calls.has(n)) problems.push(`call ${n} is deferred, but SHAPES 10.1 does not give it`)
  return { problems, methods: got.methods, calls }
}

const read = f => fs.readFileSync(path.join(repo, f), 'utf8')

function report() {
  const { problems, methods, calls } = check(read(SHAPES), read(LINE))
  if (problems.length) {
    console.log(`FAILED line-check: ${problems.length} problem${problems.length === 1 ? '' : 's'}`)
    for (const p of problems) console.log('  - ' + p)
    return 1
  }
  const ns = [...new Set(methods.map(m => m.n))].sort((a, b) => a - b)
  const waits = [...DEFERRED].map(([n, why]) => `call ${n} waits: ${why}`).join('; ')
  console.log(`ok line-check: Line's ${methods.length} methods are SHAPES 10.1's calls ${ns.join(', ')} of ${calls.size}; ${waits}`)
  return 0
}

// --selftest: each plant is one edit to one of the two texts; the check must fail on each.
function selftest() {
  const shapes = read(SHAPES), line = read(LINE)
  const missed = []
  const clean = check(shapes, line).problems
  if (clean.length) missed.push(`the real texts fail: ${clean.join('; ')}`)
  const swap = (text, a, b) => { if (!text.includes(a)) missed.push(`a plant that does not apply: ${a}`); return text.replace(a, b) }
  const plants = [
    ['a method with no tag', shapes, swap(line, '  // 2: take:', '  // take:')],
    ['a method added with no tag', shapes, swap(line, '  // 2: take:', '  // a helper, no call of 10.1\n  helper(): void\n  // 2: take:')],
    ['a tag SHAPES does not give', shapes, swap(line, '  // 2: take:', '  // 9: take:')],
    ['a call left out', shapes, swap(line, /\n {2}\/\/ 2: take:[\s\S]*?take\(buf: Uint8Array\): number/.exec(line)?.[0] ?? '\n  // 2: take:', '')],
    ['a deferred call put in', shapes, swap(line, '  // 5: drain the recorder:', '  // 4: read health: the health rows.\n  readHealth(buf: Uint8Array): number\n  // 5: drain the recorder:')],
    ['a tag naming another call', shapes, swap(line, '  // 6: read rows:', '  // 6: read row:')],
    ['two tags on one method', shapes, swap(line, '  // 7: listen:', '  // 6: read rows: again\n  // 7: listen:')],
    ['a method twice', shapes, swap(line, '  // 8: open or close a resource: close', '  // 8: open or close a resource: open again\n  open(name: string): number\n  // 8: open or close a resource: close')],
    ['a call added to 10.1', swap(shapes, '| 8 | open or close a resource |', '| 9 | read the moon | A buffer | Moon rows | S |\n| 8 | open or close a resource |'), line],
    ['a call gone from 10.1', swap(shapes, /\n\| 3 \| open or close a subscription \|[^\n]*/.exec(shapes)?.[0] ?? '\n| 3 |', ''), line],
    ['a call renamed in 10.1', swap(shapes, '| 1 | hand in |', '| 1 | hand over |'), line],
    ['no interface', shapes, swap(line, 'export interface Line {', 'export interface Lines {')],
    ['something not a method', shapes, swap(line, '  // 2: take:', '  readonly size: number\n  // 2: take:')],
  ]
  for (const [what, s, l] of plants) if (!check(s, l).problems.length) missed.push(`${what}: the check passed`)
  if (missed.length) {
    console.log(`FAILED line-check --selftest: ${missed.length} case${missed.length === 1 ? '' : 's'} went wrong`)
    for (const m of missed) console.log('  - ' + m)
    return 1
  }
  console.log(`ok line-check --selftest: ${plants.length} plants, each fails the check; the real texts pass`)
  return 0
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  process.exit(process.argv.includes('--selftest') ? selftest() : report())
}
