#!/usr/bin/env node
// The line check (server/DESIGN.md 5, gate 13): `server/line.ts`'s calls are SHAPES 10.1's, as
// the server page's 2.6 draws them.
//
//   node tools/line-check.mjs              check the repo; ends "ok line-check: ..."
//   node tools/line-check.mjs --selftest   plant each kind of mismatch in a copy of the three
//                                          texts; every plant must fail the check for its own
//                                          reason, and the real texts pass
//
// Why: SHAPES 10.1 says the list of calls is short and lives in one checked file, and adding a
// call fails the build until a layer page names it. The file is server/line.ts, its interface
// `Line`; the table is SHAPES 10.1's; the layer page is the server page, whose 2.6 sketches
// `Line` with each method's call number.
//
// How: the file declares `Line` once, in code, as `export interface Line {`. Each method stands
// alone on its line, with no comment after it, and in the comment just above it `// N: <the
// call's name in 10.1>:`. The check holds that every method has one such tag; that each tag's
// number is a row of 10.1's table and its name that row's; that the methods are 2.6's, each
// with 2.6's number and signature; that every row is a method but the calls that wait for a
// later slice (DEFERRED, each with its name in 10.1 and why); that no method's name is used
// twice; that every row of 10.1's table starts with a plain number; and that `ReadQuery`'s forms
// are call 6's, in order. What text cannot see, the type check holds: the file names, in
// `Holds<Exact<...>>`, `Line`'s keys (wherever an interface adds to it), what `line()` gives,
// what `installLine` takes and `ReadQuery`'s forms; this check holds those lists to the methods
// and the forms.
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { mask } from './rule-scan.mjs'

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const SHAPES = 'spec/SHAPES.md'
const DESIGN = 'server/DESIGN.md'
const LINE = 'server/line.ts'

// Calls of 10.1 that `Line` leaves out for now, each with its name in 10.1 and why.
// None since slice 1b's step H8, which brought call 4, read health (spec/SHELL.md 2.8, "As built at H8").
const DEFERRED = new Map()

// A signature with its spaces taken out, so two that differ only in spacing are one.
const sig = s => s.replace(/\s+/g, ' ').replace(/\s*([(),:|=>[\]{};<?])\s*/g, '$1').trim()

// What stands at the top of `s`, outside any (), [], {} or <> (an arrow's `>` closes nothing).
const top = s => {
  let depth = 0, out = ''
  for (let k = 0; k < s.length; k++) {
    const c = s[k]
    if ('([{<'.includes(c)) depth++
    else if (')]}'.includes(c) || (c === '>' && s[k - 1] !== '=')) depth = Math.max(0, depth - 1)
    else if (depth === 0) out += c
  }
  return out
}

// SHAPES 10.1's calls: number -> name, from its table.
export function shapesCalls(text) {
  const from = text.indexOf('### 10.1 ')
  if (from < 0) return { calls: new Map(), forms: [], problems: [`${SHAPES}: no section 10.1`] }
  const end = text.indexOf('\n### ', from + 1)
  const calls = new Map()
  const problems = []
  const forms = []
  for (const row of text.slice(from, end < 0 ? undefined : end).split('\n')) {
    if (!row.trim().startsWith('|') || /^\|\s*#\s*\|/.test(row) || /^\|[-\s|:]+$/.test(row)) continue
    const m = /^\|\s*(\d+)\s*\|\s*([^|]*?)\s*\|([^|]*)\|/.exec(row)
    if (!m) { problems.push(`${SHAPES} 10.1: a row of the table whose first cell is not a plain number: ${row.slice(0, 40)}`); continue }
    const n = Number(m[1])
    if (calls.has(n)) problems.push(`${SHAPES} 10.1: call ${n} is in the table twice`)
    calls.set(n, m[2].toLowerCase())
    // Call 6's forms, from what goes in: "(1) by key, ...; (2) by number, ...; (3) a pass, ...".
    if (n === 6) for (const f of m[3].matchAll(/\((\d)\) (?:by |a )?([a-z]+)/g)) forms.push(`${f[1]}:${f[2]}`)
  }
  if (!calls.size) problems.push(`${SHAPES} 10.1: no table of calls`)
  return { calls, forms, problems }
}

// The server page's 2.6 sketch of `Line`: name -> { n, sig }, each line's methods with the
// call number its comment starts with.
export function sketch(text) {
  const from = text.indexOf('### 2.6 ')
  const end = text.indexOf('\n### ', from + 1)
  const block = from < 0 ? null : /```ts\n([\s\S]*?)```/.exec(text.slice(from, end < 0 ? undefined : end))
  const body = block && /^export interface Line \{\n([\s\S]*?)^\}/m.exec(block[1])
  if (!body) return { methods: new Map(), problems: [`${DESIGN} 2.6: no sketch \`export interface Line { ... }\``] }
  const methods = new Map()
  const problems = []
  for (const l of body[1].split('\n')) {
    if (!l.trim()) continue
    const m = /^(.*?)\/\/\s*(\d+)\b/.exec(l)
    if (!m) { problems.push(`${DESIGN} 2.6: a line of the sketch with no call number: ${l.trim()}`); continue }
    for (const part of m[1].split(';').map(x => x.trim()).filter(Boolean)) {
      const name = /^([A-Za-z_$][\w$]*)\(/.exec(part)
      if (!name) { problems.push(`${DESIGN} 2.6: not a method of the sketch: ${part}`); continue }
      if (top(part).includes(',')) problems.push(`${DESIGN} 2.6: \`${name[1]}\` runs into another method after a comma`)
      if (methods.has(name[1])) problems.push(`${DESIGN} 2.6: \`${name[1]}\` is a method of the sketch twice`)
      methods.set(name[1], { n: Number(m[2]), sig: sig(part) })
    }
  }
  return { methods, problems }
}

// `Line`'s methods, each with its tag: [{ name, line, n, said, sig }].
export function lineMethods(text) {
  const code = mask(text, false)
  const decls = [...code.matchAll(/(?<![\w$])(?:interface|type|class|enum|namespace|module|function|const|let|var)\s+Line(?![\w$])/g)]
  const problems = []
  if (decls.length > 1) problems.push(`${LINE}: declares \`Line\` ${decls.length} times, not once`)
  // Found in code, so a copy in a comment is no `Line`.
  const start = /^export interface Line \{$/m.exec(code)
  if (!start) return { methods: [], problems: [...problems, `${LINE}: no \`export interface Line {\``] }
  const lines = text.slice(start.index).split('\n')
  const at = text.slice(0, start.index).split('\n').length
  const methods = []
  let tags = []
  for (let k = 1; k < lines.length; k++) {
    const l = lines[k].trim()
    if (l === '}') break
    const tag = /^\/\/\s*(\d+):\s*(.*)$/.exec(l)
    if (tag) { tags.push({ n: Number(tag[1]), said: tag[2].toLowerCase() }); continue }
    if (l.startsWith('//') || l === '') continue
    const m = /^([A-Za-z_$][\w$]*)\s*(\??)\s*\(/.exec(l)
    if (!m) { problems.push(`${LINE}:${at + k}: not a method of \`Line\`: ${l}`); tags = []; continue }
    if (m[2]) problems.push(`${LINE}:${at + k}: \`${m[1]}\` may not be optional: a call is always there`)
    if (/\/\/|\/\*/.test(l)) problems.push(`${LINE}:${at + k}: \`${m[1]}\` has a comment after it: its words go in the tag above`)
    if (/[;,]/.test(top(l))) problems.push(`${LINE}:${at + k}: \`${m[1]}\` does not stand alone on its line: one method a line`)
    if (tags.length !== 1) problems.push(`${LINE}:${at + k}: \`${m[1]}\` has ${tags.length} tags \`// N: <call>:\` above it, not 1`)
    methods.push({ name: m[1], line: at + k, sig: sig(l), ...(tags[0] ?? { n: NaN, said: '' }) })
    tags = []
  }
  return { methods, problems }
}

// The lists the file asks the type check to hold, and `ReadQuery`'s forms: { keys, forms,
// holds, problems }. `keys` is the names in `Holds<Exact<keyof Line, ...>>`.
export function typeLists(text) {
  const code = mask(text, false)
  const problems = []
  const union = s => [...s.matchAll(/'([^']*)'/g)].map(m => m[1])
  const raw = re => { const m = re.exec(code); return m ? text.slice(m.index, m.index + m[0].length) : null }
  const keys = raw(/Holds<Exact<keyof Line,[^>]*>>/)
  const formsHeld = raw(/Holds<Exact<ReadQuery\['form'\],[^>]*>>/)
  for (const [what, re] of [['what line() gives', /Holds<Exact<ReturnType<typeof line>, Line>>/], ['what installLine takes', /Holds<Exact<Parameters<typeof installLine>, \[l: Line\]>>/]]) {
    if (!re.test(code)) problems.push(`${LINE}: no \`Holds<Exact<...>>\` of ${what}`)
  }
  if (keys === null) problems.push(`${LINE}: no \`Holds<Exact<keyof Line, ...>>\` naming its methods`)
  if (formsHeld === null) problems.push(`${LINE}: no \`Holds<Exact<ReadQuery['form'], ...>>\` naming its forms`)
  if (!/type Holds<T extends true> = T/.test(code) || !/type Exact<A, B> = \[A\] extends \[B\] \? \(\[B\] extends \[A\] \? true : false\) : false/.test(code)) {
    problems.push(`${LINE}: \`Holds\` or \`Exact\` is not the check's own`)
  }
  const query = /^export type ReadQuery =([\s\S]*?)\n\n/m.exec(code)
  const forms = query ? [...text.slice(query.index, query.index + query[0].length).matchAll(/(?:\/\*\* (\d): [^\n]*\n\s*)?\| \{ form: '([^']*)'/g)].map(m => `${m[1] ?? '?'}:${m[2]}`) : []
  if (!query) problems.push(`${LINE}: no \`export type ReadQuery =\``)
  return { keys: keys === null ? null : union(keys.replace(/^[^,]*,/, '')), held: formsHeld === null ? null : union(formsHeld.replace(/^[^,]*\],/, '')), forms, problems }
}

// The check over the three texts: a list of problems, empty when they agree.
export function check(shapesText, designText, lineText, deferred = DEFERRED) {
  const DEFERRED = deferred
  const { calls, forms: shapesForms, problems } = shapesCalls(shapesText)
  const drawn = sketch(designText)
  const got = lineMethods(lineText)
  const lists = typeLists(lineText)
  problems.push(...drawn.problems, ...got.problems, ...lists.problems)
  const same = (a, b) => a.length === b.length && a.every((x, k) => x === b[k])
  if (!same(lists.forms, shapesForms)) problems.push(`${LINE}: \`ReadQuery\`'s forms are ${lists.forms.join(', ') || 'none'}, but SHAPES 10.1 call 6's are ${shapesForms.join(', ') || 'none'}`)
  if (lists.held !== null && !same([...lists.held].sort(), lists.forms.map(f => f.slice(2)).sort())) problems.push(`${LINE}: the type check holds \`ReadQuery\`'s forms as ${lists.held.join(', ')}, not ${lists.forms.map(f => f.slice(2)).join(', ')}`)
  if (lists.keys !== null && !same([...lists.keys].sort(), got.methods.map(m => m.name).sort())) problems.push(`${LINE}: the type check holds \`Line\`'s keys as ${lists.keys.join(', ')}, not its methods ${got.methods.map(m => m.name).join(', ')}`)
  for (const [n, { name }] of DEFERRED) {
    if (!calls.has(n)) problems.push(`call ${n} is deferred, but SHAPES 10.1 does not give it`)
    else if (calls.get(n) !== name) problems.push(`call ${n} is deferred as "${name}", but SHAPES 10.1 names it "${calls.get(n)}"`)
  }
  // 2.6's sketch against 10.1.
  const sketched = new Set()
  for (const [name, { n }] of drawn.methods) {
    sketched.add(n)
    if (!calls.has(n)) problems.push(`${DESIGN} 2.6 draws \`${name}\` as call ${n}, which SHAPES 10.1 does not give`)
    if (DEFERRED.has(n)) problems.push(`${DESIGN} 2.6 draws \`${name}\` as call ${n}, which is deferred (${DEFERRED.get(n).why})`)
  }
  for (const [n, name] of calls) {
    if (!sketched.has(n) && !DEFERRED.has(n)) problems.push(`SHAPES 10.1 call ${n}, "${name}", is no method of ${DESIGN} 2.6's sketch`)
  }
  // The file against 10.1 and 2.6.
  const names = new Set()
  for (const m of got.methods) {
    if (names.has(m.name)) problems.push(`${LINE}:${m.line}: \`${m.name}\` is a method twice`)
    names.add(m.name)
    const drawnAs = drawn.methods.get(m.name)
    if (!drawnAs) problems.push(`${LINE}:${m.line}: \`${m.name}\` is not in ${DESIGN} 2.6's sketch: a call is added there first`)
    else if (m.sig !== drawnAs.sig) problems.push(`${LINE}:${m.line}: \`${m.name}\`'s signature is not 2.6's: ${m.sig} here, ${drawnAs.sig} there`)
    if (Number.isNaN(m.n)) continue
    if (drawnAs && m.n !== drawnAs.n) problems.push(`${LINE}:${m.line}: \`${m.name}\` is call ${m.n} here, but 2.6 makes it call ${drawnAs.n}`)
    const name = calls.get(m.n)
    if (name === undefined) problems.push(`${LINE}:${m.line}: \`${m.name}\`'s tag names call ${m.n}, which SHAPES 10.1 does not give`)
    else if (!m.said.startsWith(`${name}:`)) problems.push(`${LINE}:${m.line}: \`${m.name}\`'s tag names call ${m.n} "${m.said.split(':')[0]}", but SHAPES 10.1 names it "${name}"`)
    if (DEFERRED.has(m.n)) problems.push(`${LINE}:${m.line}: call ${m.n} is deferred (${DEFERRED.get(m.n).why}); take it out of DEFERRED in tools/line-check.mjs`)
  }
  for (const name of drawn.methods.keys()) {
    if (!names.has(name)) problems.push(`\`${name}\`, 2.6's call ${drawn.methods.get(name).n}, is no method of \`Line\` in ${LINE}`)
  }
  return { problems, methods: got.methods, calls }
}

const read = f => fs.readFileSync(path.join(repo, f), 'utf8')

function report() {
  const { problems, methods, calls } = check(read(SHAPES), read(DESIGN), read(LINE))
  if (problems.length) {
    console.log(`FAILED line-check: ${problems.length} problem${problems.length === 1 ? '' : 's'}`)
    for (const p of problems) console.log('  - ' + p)
    return 1
  }
  const ns = [...new Set(methods.map(m => m.n))].sort((a, b) => a - b)
  const waits = [...DEFERRED].map(([n, { why }]) => `; call ${n} waits: ${why}`).join('')
  console.log(`ok line-check: Line's ${methods.length} methods are SHAPES 10.1's calls ${ns.join(', ')} of ${calls.size}, as 2.6 draws them${waits}`)
  return 0
}

// --selftest: each plant is one edit to one of the three texts; the check must fail on each,
// with a problem that says the plant's own reason.
function selftest() {
  const shapes = read(SHAPES), design = read(DESIGN), line = read(LINE)
  const missed = []
  const clean = check(shapes, design, line).problems
  if (clean.length) missed.push(`the real texts fail: ${clean.join('; ')}`)
  const swap = (text, a, b) => {
    const hit = typeof a === 'string' ? text.includes(a) : a.test(text)
    if (!hit) missed.push(`a plant that does not apply: ${a}`)
    return text.replace(a, b)
  }
  const S = (a, b) => [swap(shapes, a, b), design, line]
  const D = (a, b) => [shapes, swap(design, a, b), line]
  const L = (a, b) => [shapes, design, swap(line, a, b)]
  const TAKE = /\n {2}\/\/ 2: take:[\s\S]*?take\(buf: Uint8Array\): number/
  const HEALTH = new Map([[4, { name: 'read health', why: 'a plant' }]])
  const plants = [
    ['a method with no tag', 'has 0 tags', L('  // 2: take:', '  // take:')],
    ['a method added with no tag', 'is not in server/DESIGN.md 2.6', L('  // 2: take:', '  // a helper, no call of 10.1\n  helper(): void\n  // 2: take:')],
    ['a tag SHAPES does not give', '`take`\'s tag names call 10, which SHAPES 10.1 does not give', L('  // 2: take:', '  // 10: take:')],
    ['a tag above something not a method', '`take` has 0 tags', L('  // 2: take:', '  // 2: take: the size.\n  readonly size: number\n  // two:')],
    ['a comment after a method', '`take` has a comment after it', L('  take(buf: Uint8Array): number', '  take(buf: Uint8Array): number // and peek')],
    ['a block comment after a method', '`take` has a comment after it', L('  take(buf: Uint8Array): number', '  take(buf: Uint8Array): number /* x */')],
    ['two methods on one line, by a comma', '`take` does not stand alone', L('  take(buf: Uint8Array): number', '  take(buf: Uint8Array): number, peek(buf: Uint8Array): number')],
    ['a copy of Line in a comment, and the real one grows', '`peek` is not in server/DESIGN.md 2.6', [shapes, design, swap(swap(line, 'export interface Line {', '/*\nexport interface Line {\n}\n*/\nexport interface Line {'), '  // 2: take:', '  // 2: take: again.\n  peek(buf: Uint8Array): number\n  // 2: take:')]],
    ['no type check of what line() gives', 'of what line() gives', L('  Holds<Exact<ReturnType<typeof line>, Line>>,\n', '')],
    ['no type check of what installLine takes', 'of what installLine takes', L('  Holds<Exact<Parameters<typeof installLine>, [l: Line]>>,\n', '')],
    ['no type check of the keys', 'naming its methods', L(/ {2}Holds<Exact<keyof Line,[^\n]*\n/, '')],
    ['no type check of the forms', 'naming its forms', L(/ {2}Holds<Exact<ReadQuery\['form'\],[^\n]*\n/, '')],
    ['a key the type check holds that is no method', 'holds `Line`\'s keys as', L("'close' | 'fresh'>>", "'close' | 'fresh' | 'peek'>>")],
    ['a form the type check holds that is no form', 'holds `ReadQuery`\'s forms as', L("'count' | 'marks'>>", "'count' | 'marks' | 'moon'>>")],
    ['a Holds of its own', 'is not the check\'s own', L('type Holds<T extends true> = T', 'type Holds<T> = T')],
    ['a form added to ReadQuery', '`ReadQuery`\'s forms are', L("  | { form: 'count' }", "  | { form: 'count' }\n  | { form: 'moon' }")],
    ['a form renamed in 10.1', 'but SHAPES 10.1 call 6\'s are', S('(2) by number, row numbers', '(2) by place, row numbers')],
    ['a row of 10.1 in bold', 'whose first cell is not a plain number', S('| 8 | open or close a resource |', '| **10** | read the moon | A buffer | Moon rows | S |\n| 8 | open or close a resource |')],
    ['a row of 10.1 behind a space', 'whose first cell is not a plain number', S('| 8 | open or close a resource |', ' | 10 | read the moon | A buffer | Moon rows | S |\n| 8 | open or close a resource |')],
    ['two methods on a line of 2.6, by a comma', '`take` runs into another method after a comma', D('take(buf: Uint8Array): number    ', 'take(buf: Uint8Array): number, peek(buf: Uint8Array): number')],
    ['not a method in 2.6', 'not a method of the sketch', D('number                                // 5', 'number; readonly size: number      // 5')],
    ['a method twice in 2.6', 'is a method of the sketch twice', D('number                                // 5', 'number; take(buf: Uint8Array): number // 5')],
    ['a call left out', '`take`, 2.6\'s call 2, is no method', L(TAKE, '')],
    // The deferred calls, with call 4 deferred again as it was before H8 (the list is empty now).
    ['a deferred call put in', 'call 4 is deferred (a plant); take it out of DEFERRED', [shapes, design, line], HEALTH],
    ['a tag naming another call', 'but SHAPES 10.1 names it', L('  // 6: read rows:', '  // 6: read row:')],
    ['a tag running into the call\'s name', 'but SHAPES 10.1 names it', L('  // 6: read rows:', '  // 6: read rowsy:')],
    ['two tags on one method', 'has 2 tags', L('  // 7: listen:', '  // 6: read rows: again\n  // 7: listen:')],
    ['a method twice', 'is a method twice', L('  // 8: open or close a resource: close', '  // 8: open or close a resource: open again\n  open(name: string, opts: Uint8Array): number\n  // 8: open or close a resource: close')],
    ['two methods on one line', 'one method a line', L('  take(buf: Uint8Array): number', '  take(buf: Uint8Array): number; peek(buf: Uint8Array): number')],
    ['a method added under a call\'s tag', '`peek` is not in server/DESIGN.md 2.6', L('  // 5: drain the recorder:', '  // 2: take: again, faster.\n  peek(buf: Uint8Array): number\n  // 5: drain the recorder:')],
    ['a second interface Line', 'declares `Line` 2 times', L(/\n?$/, '\nexport interface Line {\n  // 2: take: again.\n  peek(buf: Uint8Array): number\n}\n')],
    ['an interface Line that extends another', 'no `export interface Line {`', L('export interface Line {', 'export interface Line extends More {')],
    ['two tags swapped', '`take` is call 5 here, but 2.6 makes it call 2', L('  // 2: take: the items', '  // 5: drain the recorder: the items')],
    ['an optional method', 'may not be optional', L('  take(buf: Uint8Array): number', '  take?(buf: Uint8Array): number')],
    ['a signature changed in the file', 'signature is not 2.6\'s', L('  close(res: number): void', '  close(res: number): number')],
    ['a signature changed in 2.6', 'signature is not 2.6\'s', D('drainTape(buf: Uint8Array): number', 'drainTape(buf: Uint8Array, len: number): number')],
    ['a method gone from 2.6', '`close` is not in server/DESIGN.md 2.6', D('; close(res: number): void', '')],
    ['a method\'s number changed in 2.6', 'but 2.6 makes it call 3', D('number                                // 5', 'number                                // 3')],
    ['a deferred call in 2.6', 'which is deferred', [shapes, design, line], HEALTH],
    ['a line of 2.6 with no number', 'with no call number', D('number                                // 5', 'number')],
    ['no sketch in 2.6', 'no sketch', D('export interface Line {\n  handIn', 'export interface Lines {\n  handIn')],
    ['a call added to 10.1', 'is no method of server/DESIGN.md 2.6\'s sketch', S('| 8 | open or close a resource |', '| 10 | read the moon | A buffer | Moon rows | S |\n| 8 | open or close a resource |')],
    ['a call gone from 10.1', '`sub`\'s tag names call 3, which SHAPES 10.1 does not give', S(/\n\| 3 \| open or close a subscription \|[^\n]*/, '')],
    ['a call gone from 10.1, seen from 2.6', '2.6 draws `sub` as call 3, which SHAPES 10.1 does not give', S(/\n\| 3 \| open or close a subscription \|[^\n]*/, '')],
    ['a call renamed in 10.1', 'but SHAPES 10.1 names it "hand over"', S('| 1 | hand in |', '| 1 | hand over |')],
    ['the deferred call renamed in 10.1', 'deferred as "read health", but SHAPES 10.1 names it', S('| 4 | read health |', '| 4 | read wealth |'), HEALTH],
    ['the deferred call gone from 10.1', 'call 4 is deferred, but SHAPES 10.1 does not give it', S(/\n\| 4 \| read health \|[^\n]*/, ''), HEALTH],
    ['a call twice in 10.1', 'is in the table twice', S('| 4 | read health |', '| 5 | read health |')],
    ['no table in 10.1', 'no table of calls', S(/\n\| \d+ \| [^\n]*/g, '')],
    ['no section 10.1', 'no section 10.1', S('### 10.1 ', '### 10.0 ')],
    ['no interface', 'no `export interface Line {`', L('export interface Line {', 'export interface Lines {')],
    ['something not a method', 'not a method of `Line`', L('  // 2: take:', '  readonly size: number\n  // 2: take:')],
  ]
  for (const [what, says, [s, d, l], deferred] of plants) {
    const got = check(s, d, l, deferred).problems
    if (!got.some(p => p.includes(says))) missed.push(`${what}: the check gave ${got.length ? got.join('; ') : 'nothing'}, not "${says}"`)
  }
  // Forms that differ only in spacing or case pass.
  const allowed = [
    ['spaces in 2.6', D('drainTape(buf: Uint8Array): number', 'drainTape( buf : Uint8Array ) : number')],
    ['spaces in the file', L('  take(buf: Uint8Array): number', '  take(buf:Uint8Array):number')],
    ['capitals in 10.1', S('| 1 | hand in |', '| 1 | Hand In |')],
    ['an arrow inside a generic, in both', [shapes, swap(design, 'take(buf: Uint8Array): number    ', 'take(buf: Uint8Array): Map<(a: number) => void, number>'), swap(line, '  take(buf: Uint8Array): number', '  take(buf: Uint8Array): Map<(a: number) => void, number>')]],
  ]
  for (const [what, [s, d, l]] of allowed) {
    const got = check(s, d, l).problems
    if (got.length) missed.push(`${what} is allowed, but the check gave ${got.join('; ')}`)
  }
  if (missed.length) {
    console.log(`FAILED line-check --selftest: ${missed.length} case${missed.length === 1 ? '' : 's'} went wrong`)
    for (const m of missed) console.log('  - ' + m)
    return 1
  }
  console.log(`ok line-check --selftest: ${plants.length} plants, each fails the check for its own reason; ${allowed.length} allowed forms and the real texts pass`)
  return 0
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  process.exit(process.argv.includes('--selftest') ? selftest() : report())
}
