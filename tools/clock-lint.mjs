#!/usr/bin/env node
// TEST-02's lint (spec/RECORDER.md 2.9): only one file reads a clock, a random source or a timer.
//
//   node tools/clock-lint.mjs                 lint the repo; ends "ok clock-lint: ..."
//   node tools/clock-lint.mjs --root <dir>    lint a copy laid out like the repo
//   node tools/clock-lint.mjs --selftest      plant each name in a copy of a clean fixture; every
//                                             plant must turn the lint red, the clean copy must pass
//
// Why: a seed must run the same twice (TEST-02). The world gives time and ids through one file,
// client/src/world.ts, which the client and the server both import (STATUS, 2026-12-07). Any
// other read of a clock or a random source makes two runs of one seed differ.
//
// What it reads: every TypeScript or JavaScript file (.ts .mts .cts .tsx .js .mjs .cjs .jsx)
// under client/src/ and server/, but those under server/test/. The page names four of these
// endings; the other four are read too, so a file cannot step around the lint by its name. It
// reads code only: comments are blanked and strings set apart by rule-scan's `mask`, which reads
// the code inside a template's `${ }` as code.
//
// What fails, outside client/src/world.ts:
//   - the names Date, performance, hrtime, uptime, crypto, getRandomValues, randomUUID,
//     setTimeout, setInterval, setImmediate and eval, anywhere in code: as a name, a property or
//     a type. Two more read a clock and fail too: DateTimeFormat (whose format() with no date
//     reads the clock) and Temporal (Temporal.Now);
//   - Math.random, as Math.random, Math?.random, Math['random'], or `random` taken out of Math
//     by a destructuring;
//   - Function( and new Function, which run text as code, as eval does;
//   - a string whose whole text is one of the names above, `random` or `Function`, as in
//     globalThis['Date'] or Reflect.get(globalThis, 'Date');
//   - a `\u` escape in code outside a string: `D\u0061te` is the name Date;
//   - an import of crypto, perf_hooks or timers, with or without `node:`, their subpaths too
//     (timers/promises): by import, export from, import() or require().
//
// Its limits: a name built at run time (globalThis['Da' + 'te']), and code it does not read.
// TEST-02's check, two processes alike and seeds A, B, A in one, is the net for both
// (spec/RECORDER.md 2.9, 5.3's RP7 and RP8).
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { spawnSync } from 'node:child_process'
import { mask } from './rule-scan.mjs'

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const ROOTS = ['client/src', 'server']
const SKIP = 'server/test'
const ONE_FILE = 'client/src/world.ts'
const CODE = /\.(?:ts|mts|cts|tsx|js|mjs|cjs|jsx)$/

const NAMES = ['Date', 'performance', 'hrtime', 'uptime', 'crypto', 'getRandomValues', 'randomUUID',
  'setTimeout', 'setInterval', 'setImmediate', 'eval', 'DateTimeFormat', 'Temporal']
const MODULES = /^(?:node:)?(?:crypto|perf_hooks|timers)(?:\/.*)?$/

// Each check: what it names in a finding, and a regular expression over the code (comments
// blanked). A hit inside a string is no hit.
const CHECKS = [
  ...NAMES.map(name => [name, new RegExp(`(?<![\\w$])${name}(?![\\w$])`, 'g')]),
  ['Math.random', /(?<![\w$])Math\s*(?:\?\.|\.)\s*random(?![\w$])/g],
  ['Math.random', /\{[^{}]*(?<![\w$])random(?![\w$])[^{}]*\}\s*=\s*Math(?![\w$])/g],
  ['Function(', /(?<![\w$])Function\s*\(/g],
  ['Function(', /(?<![\w$])new\s+Function(?![\w$])/g],
  ['a \\u escape', /\\u/g],
]
const QUOTED = new Set([...NAMES, 'random', 'Function'])
const IMPORTS = /(?:(?<![\w$.])(?:from|import)|(?<![\w$.])(?:import|require)\s*\()\s*$/

const lineOf = (text, at) => text.slice(0, at).split('\n').length

// The findings in one file's text: { line, what }.
export function lintText(src) {
  const strings = new Uint8Array(src.length)
  const code = mask(src, false, strings)
  const found = []
  for (const [what, re] of CHECKS) {
    re.lastIndex = 0
    for (let m; (m = re.exec(code));) if (!strings[m.index]) found.push({ line: lineOf(code, m.index), what })
  }
  // Each quoted string that starts in code: one of the names, or a module named by an import?
  for (let k = 0; k < src.length; k++) {
    if (!strings[k] || (k > 0 && strings[k - 1]) || !`'"\``.includes(src[k])) continue
    let end = k + 1
    while (end < src.length && strings[end] && src[end] !== src[k]) { if (src[end] === '\\') end++; end++ }
    const name = src.slice(k + 1, end)
    if (MODULES.test(name) && IMPORTS.test(code.slice(Math.max(0, k - 80), k))) found.push({ line: lineOf(code, k), what: `an import of ${name}` })
    else if (QUOTED.has(name)) found.push({ line: lineOf(code, k), what: name === 'random' ? 'Math.random' : name === 'Function' ? 'Function(' : name })
  }
  return found.sort((a, b) => a.line - b.line || a.what.localeCompare(b.what))
}

// Every file the lint reads under `root`, as paths relative to it with `/`.
export function filesOf(root) {
  const out = []
  const seen = new Set()
  const walk = rel => {
    const abs = path.join(root, rel)
    const real = fs.realpathSync(abs)
    if (seen.has(real)) return
    seen.add(real)
    for (const name of fs.readdirSync(abs)) {
      const r = `${rel}/${name}`
      // statSync follows a link, so a linked folder is read like any other.
      const st = fs.statSync(path.join(root, r))
      if (st.isDirectory()) { if (r !== SKIP) walk(r) } else if (st.isFile() && CODE.test(name)) out.push(r)
    }
  }
  for (const r of ROOTS) if (fs.existsSync(path.join(root, r))) walk(r)
  return out.sort()
}

// The lint over `root`: { files, problems }, each problem "file:line: what".
export function lint(root) {
  const files = filesOf(root)
  const problems = []
  for (const f of files) {
    if (f === ONE_FILE) continue
    for (const { line, what } of lintText(fs.readFileSync(path.join(root, f), 'utf8'))) problems.push(`${f}:${line}: ${what} outside ${ONE_FILE}`)
  }
  return { files, problems }
}

function report(root, label) {
  const { files, problems } = lint(root)
  console.log(`clock-lint: ${label}: ${files.length} file${files.length === 1 ? '' : 's'} under ${ROOTS.join('/, ')}/ (${SKIP}/ left out)`)
  if (problems.length) {
    console.log(`\nFAILED clock-lint: ${problems.length} problem${problems.length === 1 ? '' : 's'}`)
    for (const p of problems.slice(0, 60)) console.log('  - ' + p)
    return 1
  }
  console.log(`\nok clock-lint: ${files.length} file${files.length === 1 ? '' : 's'}, no clock, random source or timer outside ${ONE_FILE}`)
  return 0
}

// --selftest. The fixture is a clean copy of the layout: tools/clock-lint/clean/. Each plant
// writes one line into one file of a fresh copy; the lint must name what was planted, and only
// that. The clean copy must pass, and so must the copies whose plant sits where reads are let in.
const FIXTURE = path.join(repo, 'tools', 'clock-lint', 'clean')
const PLANTS = [
  // [the name the lint must give, the file, the line planted]
  ['Date', 'server/main.ts', 'export const t = Date.now()'],
  ['Date', 'client/src/lens.ts', 'export const d: Date | null = null'],
  ['performance', 'server/main.ts', 'export const t = performance.now()'],
  ['hrtime', 'server/main.ts', 'export const t = process.hrtime.bigint()'],
  ['uptime', 'server/main.ts', 'export const t = process.uptime()'],
  ['Math.random', 'server/main.ts', 'export const r = Math.random()'],
  ['Math.random', 'client/src/lens.ts', 'export const r = Math ?. random()'],
  ['Math.random', 'server/main.ts', "export const r = Math['random']()"],
  ['Math.random', 'server/main.ts', 'const { random: draw } = Math; export const r = draw()'],
  ['crypto', 'server/main.ts', 'export const c = globalThis.crypto'],
  ['getRandomValues', 'server/main.ts', 'export const g = (o: any) => o.getRandomValues(new Uint8Array(8))'],
  ['randomUUID', 'client/src/lens.ts', 'export const u = (o: any) => o.randomUUID()'],
  ['setTimeout', 'server/main.ts', 'setTimeout(() => {}, 1)'],
  ['setInterval', 'server/main.ts', 'export const h = (g: any) => g.setInterval'],
  ['setImmediate', 'client/src/lens.ts', 'setImmediate(() => {})'],
  ['eval', 'server/main.ts', "export const e = eval('1')"],
  ['Function(', 'server/main.ts', "export const f = Function('return 1')"],
  ['Function(', 'server/main.ts', "export const f = new Function"],
  ['DateTimeFormat', 'server/main.ts', 'export const s = new Intl.DateTimeFormat().format()'],
  ['Temporal', 'server/main.ts', 'export const s = (globalThis as any).Temporal'],
  ['Date', 'server/main.ts', "export const t = (globalThis as any)['Date'].now()"],
  ['Date', 'server/main.ts', 'export const t = Reflect.get(globalThis, "Date").now()'],
  ['hrtime', 'server/main.ts', 'export const t = (process as any)[`hrtime`]()'],
  ['Math.random', 'server/main.ts', "export const r = Reflect.get(Math, 'random')()"],
  ['a \\u escape', 'server/main.ts', 'export const t = D\\u0061te.now()'],
  ['an import of node:crypto', 'server/main.ts', "import { randomBytes } from 'node:crypto'"],
  ['an import of crypto', 'server/main.ts', "import * as c from \"crypto\""],
  ['an import of perf_hooks', 'client/src/lens.ts', "export { monitorEventLoopDelay } from 'perf_hooks'"],
  ['an import of node:timers', 'server/main.ts', "import 'node:timers'"],
  ['an import of node:timers/promises', 'server/main.ts', "export const p = import('node:timers/promises')"],
  ['an import of timers', 'server/main.mjs', "const t = require('timers')"],
  // Where the code sits: inside a template's `${ }`, after a stray quote, in a regex's shadow.
  ['Date', 'server/main.ts', 'export const s = `at ${Date.now()}`'],
  ['Date', 'server/main.ts', 'export const s = `a${ "`" }b${Date.now()}`'],
  ['Date', 'server/main.ts', 'export const s = `a${`b${Date.now()}`}c`'],
  ['Date', 'server/main.ts', 'export function f(s: string) { return /"/.test(s) }\nexport const t = Date.now()'],
  ['Date', 'server/main.ts', "export const q = 'it\\'s'; export const t = Date.now()"],
  // Where the file sits: every ending is read; server/test/ and the one file are the only ways out.
  ['Date', 'server/derive/mark.cts', 'export const t = Date.now()'],
  ['Date', 'server/derive/mark.tsx', 'export const t = Date.now()'],
  ['Date', 'client/src/sub/world.ts', 'export const t = Date.now()'],
  ['Date', 'server/testing/clock.ts', 'export const t = Date.now()'],
  ['Date', 'server/test.ts', 'export const t = Date.now()'],
  ['Date', 'server/derive/test/clock.ts', 'export const t = Date.now()'],
]
// Plants that must stay green: the one file, server/test/, comments, strings, longer names.
const LET_IN = [
  ['client/src/world.ts', 'export const t = Date.now() + Math.random() + performance.now()'],
  ['server/test/clock.ts', "import { setTimeout as wait } from 'node:timers/promises'; export const t = Date.now()"],
  ['server/main.ts', '// Date.now(), Math.random(), setTimeout\nexport const s = "Date.now() eval(x) Function(" + \'crypto box\''],
  ['server/main.ts', 'export const s = `Date ${"performance"} uptime`'],
  ['server/main.ts', 'export const updated = 1, candidate = 2, setTimeoutMs = 3, myDate = 4, evaluate = 5, randomly = 6'],
  ['server/main.ts', "export const m = { from: 'node:crypto-ish', note: 'timers' }"],
  ['server/main.ts', "import { x } from './crypto.ts'"],
  ['server/main.ts', "export const s = 'the Date', t = '[object Date]', u = 'date'"],
]

function copyWith(dir, file, line) {
  fs.cpSync(FIXTURE, dir, { recursive: true })
  const f = path.join(dir, file)
  fs.mkdirSync(path.dirname(f), { recursive: true })
  const before = fs.existsSync(f) ? fs.readFileSync(f, 'utf8') : ''
  fs.writeFileSync(f, `${before}${before && !before.endsWith('\n') ? '\n' : ''}${line}\n`)
}

function selftest() {
  const missed = []
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'clock-lint-'))
  try {
    const clean = lint(FIXTURE)
    if (clean.problems.length) missed.push(`the clean fixture is red: ${clean.problems.join('; ')}`)
    if (!clean.files.includes(ONE_FILE)) missed.push(`the clean fixture holds no ${ONE_FILE}`)
    PLANTS.forEach(([want, file, line], i) => {
      const dir = path.join(tmp, `p${i}`)
      copyWith(dir, file, line)
      const got = lint(dir).problems
      const named = got.filter(p => p.startsWith(`${file}:`) && p.includes(`: ${want} outside`))
      if (!named.length || got.length !== named.length) missed.push(`${want} in ${file} (${JSON.stringify(line)}): the lint gave ${got.length ? got.join('; ') : 'nothing'}`)
    })
    LET_IN.forEach(([file, line], i) => {
      const dir = path.join(tmp, `g${i}`)
      copyWith(dir, file, line)
      const got = lint(dir).problems
      if (got.length) missed.push(`${file} (${JSON.stringify(line)}) must pass: ${got.join('; ')}`)
    })
    // A folder reached by a link is read too.
    const linked = path.join(tmp, 'link'), outside = path.join(tmp, 'outside')
    copyWith(linked, 'server/main.ts', '')
    copyWith(outside, 'clock.ts', 'export const t = Date.now()')
    fs.symlinkSync(outside, path.join(linked, 'server', 'linked'), 'dir')
    if (!lint(linked).problems.some(p => p.startsWith('server/linked/clock.ts:'))) missed.push('a clock read in a linked folder under server/ is not found')
    // The command itself: red with exit 1 on a plant, green with exit 0 on the clean copy.
    const cli = dir => spawnSync(process.execPath, [fileURLToPath(import.meta.url), '--root', dir], { encoding: 'utf8' })
    const red = cli(path.join(tmp, 'p0')), green = cli(FIXTURE)
    if (red.status !== 1 || !/^FAILED clock-lint: 1 problem$/m.test(red.stdout)) missed.push(`the command on a plant ended ${red.status}: ${red.stdout.trim().split('\n').pop()}`)
    if (green.status !== 0 || !/ok clock-lint: \d+ files?, /.test(green.stdout.trim().split('\n').pop())) missed.push(`the command on the clean copy ended ${green.status}`)
  } finally { fs.rmSync(tmp, { recursive: true, force: true }) }
  if (missed.length) {
    console.log(`FAILED clock-lint --selftest: ${missed.length} case${missed.length === 1 ? '' : 's'} went wrong`)
    for (const m of missed) console.log('  - ' + m)
    return 1
  }
  console.log(`ok clock-lint --selftest: ${PLANTS.length} plants, each caught by name and alone; ${LET_IN.length} reads let in stay green; the clean copy passes`)
  return 0
}

function main() {
  const args = process.argv.slice(2)
  if (args.includes('--selftest')) process.exit(selftest())
  const at = args.indexOf('--root')
  const root = at >= 0 ? path.resolve(args[at + 1] ?? '') : repo
  if (!fs.existsSync(root)) { console.log(`FAILED clock-lint: no such folder: ${root}`); process.exit(1) }
  process.exit(report(root, at >= 0 ? root : 'the repo'))
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main()
