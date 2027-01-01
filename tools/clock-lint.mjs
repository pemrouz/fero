#!/usr/bin/env node
// TEST-02's lint (spec/RECORDER.md 2.9): only one file reads a clock, a random source or a timer.
//
//   node tools/clock-lint.mjs                 lint the repo; ends "ok clock-lint: ..."
//   node tools/clock-lint.mjs --root <dir>    lint a copy laid out like the repo
//   node tools/clock-lint.mjs --selftest      plant each name in a copy of a clean fixture; every
//                                             plant must turn the lint red, the clean copy must pass
//
// Why: a seed must run the same twice (TEST-02). The world gives time and ids through one file,
// client/src/world.ts, which the client and the server both import. Any
// other read of a clock or a random source makes two runs of one seed differ.
//
// One more file names them, to put an app's test world in their place (spec/WORLD.md 3):
// server/test-world/clock.ts. It may name what it stands in for, `TAKEN` below, and nothing else.
//
// What it reads: every file under client/src/ and server/, but those under server/test/. A
// TypeScript or JavaScript file (.ts .mts .cts .js .mjs .cjs) is read as code, and a .json file
// for its strings (a package.json's "imports" can name a module); a .md file is left alone; any
// other file fails, a .tsx or .jsx among them, since the lint cannot read JSX and Node runs a
// file of any other ending when it is required. It reads code only: comments are blanked and
// strings set apart by rule-scan's `mask`, which reads the code inside a template's `${ }` as
// code.
//
// What fails, outside client/src/world.ts:
//   - the names Date, performance, hrtime, uptime, crypto, getRandomValues, randomUUID,
//     setTimeout, setInterval, setImmediate and eval, anywhere in code: as a name, a property or
//     a type. More that hand out the time or wait on it fail the same way: DateTimeFormat,
//     Temporal, requestAnimationFrame, requestIdleCallback, postTask, cpuUsage, resourceUsage,
//     cpus, getReport, timeStamp, timeline, waitAsync, Atomics, AbortSignal, PerformanceMark,
//     PerformanceMeasure, PerformanceObserver, and a file's times (mtime, atime, ctime,
//     birthtime, with or without Ms). So do createObjectURL (a fresh random id), WeakRef and
//     FinalizationRegistry (the collector's timing) and _compile (text run as code);
//   - the name `random` anywhere in code, so Math.random however it is reached;
//   - the name Function anywhere in code but after `instanceof`, as a type too, and a function's
//     constructor called with text or through call, apply or bind, each of which runs text as
//     code, as eval does;
//   - a string whose whole text, its escapes read, is one of the names above, `random` or
//     `Function`, as in globalThis['Date'] or Reflect.get(globalThis, 'D\x61te'), or is
//     `constructor` inside brackets;
//   - a string whose whole text names crypto, perf_hooks, timers, vm, inspector, worker_threads,
//     net, child_process, cluster or wasi, with or without `node:`,
//     their subpaths too (timers/promises), or is a `data:` URL, wherever it stands: an import,
//     require(), getBuiltinModule() or any other;
//     (`net` and `child_process` are no clock, but a test world must meet neither: two files of
//     a live process may name them and no other of these, and are read for every other name:
//     client/src/node.ts, Node's half, both, and server/folder.ts, a run's ports and its door,
//     `net` alone; spec/SHELL.md 2.12. Node's half may name `vm` too: a new context is the one
//     way to V8's collection in a process started without a flag for it, spec/MEMORY.md 2);
//   - a `\u` escape in code outside a string: `D\u0061te` is the name Date;
//   - a relative path into server/test/, whose files it does not read, or to a file of an ending
//     it does not read as code (`./clock.md`); but in server/line.ts, the one file that loads
//     native code (the server page's wall 2), the addon's own paths (`.node`, `.so`): a live
//     server's Rust, which reads its clock in its one clock file (spec/SHELL.md 2.8), and which
//     a world never loads; and in server/test-world/core.ts a `.wasm`, that world's server.
//
// Its limits: a name built at run time (globalThis['Da' + 'te']), a function's constructor
// handed on and called later, a child process, and code it does not read. TEST-02's check, two
// processes alike and seeds A, B, A in one, is the net for all of them (spec/RECORDER.md 2.9,
// 5.3's RP7 and RP8).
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
// A socket and a child process, named nowhere else.
const SOCKETS = { 'client/src/node.ts': /^(?:node:)?(?:net|child_process|vm)$/, 'server/folder.ts': /^(?:node:)?net$/ }
const CODE = /\.(?:ts|mts|cts|js|mjs|cjs)$/
const DATA = /\.(?:json|md)$/

const NAMES = ['Date', 'performance', 'hrtime', 'uptime', 'crypto', 'getRandomValues', 'randomUUID',
  'setTimeout', 'setInterval', 'setImmediate', 'eval', 'DateTimeFormat', 'Temporal',
  // more that hand out the time or wait on it
  'requestAnimationFrame', 'requestIdleCallback', 'postTask', 'cpuUsage', 'resourceUsage', 'cpus', 'getReport',
  'timeStamp', 'timeline', 'waitAsync', 'Atomics', 'AbortSignal', 'PerformanceMark', 'PerformanceMeasure',
  'PerformanceObserver', 'mtime', 'atime', 'ctime', 'birthtime', 'mtimeMs', 'atimeMs', 'ctimeMs', 'birthtimeMs',
  // more that are random: a fresh id, or the collector's timing; and one that runs text as code
  'createObjectURL', 'WeakRef', 'FinalizationRegistry', '_compile']
const MODULES = /^(?:(?:node:)?(?:crypto|perf_hooks|timers|vm|inspector|worker_threads|net|child_process|cluster|wasi)(?:\/.*)?|data:.*)$/s
// A relative path to a file of an ending the lint does not read as code.
const ELSEWHERE = /^\.\.?\/.*\.(?!(?:ts|mts|cts|js|mjs|cjs|json)$)[A-Za-z0-9]+$/
// The two files that load a server's Rust, and the endings each may name.
const NATIVE = { 'server/line.ts': /\.(?:node|so)$/, 'server/test-world/core.ts': /\.wasm$/ }
// What an app's test world puts its own in the place of.
const TAKEN = { 'server/test-world/clock.ts': new Set(['Date', 'setTimeout', 'setInterval', 'setImmediate', 'performance', 'Math.random', 'crypto', 'getRandomValues', 'randomUUID']) }

// Each check: what it names in a finding, and a regular expression over the code (comments
// blanked). A hit inside a string is no hit.
const CHECKS = [
  ...NAMES.map(name => [name, new RegExp(`(?<![\\w$])${name}(?![\\w$])`, 'g')]),
  ['Math.random', /(?<![\w$])random(?![\w$])/g],
  // Function anywhere but after instanceof: as a type too, since code cannot be told from a type.
  ['Function(', /(?<!(?<![\w$])instanceof\s+)(?<![\w$])Function(?![\w$])/g],
  // A function's constructor called with text, or through call, apply or bind.
  ['Function(', /\.\s*constructor\s*(?:\)\s*)?(?:\(\s*[^)\s]|(?:\?\.|\.)\s*(?:call|apply|bind)(?![\w$]))/g],
  ['a \\u escape', /\\u/g],
]
const QUOTED = new Set([...NAMES, 'random', 'Function'])

// A string literal's text, its escapes read as the language reads them.
const ESCAPED = { n: '\n', r: '\r', t: '\t', b: '\b', f: '\f', v: '\v', '\n': '', '\r\n': '', '\r': '', '\u2028': '', '\u2029': '' }
const decode = raw => raw.replace(/\\(?:x([0-9a-fA-F]{2})|u\{([0-9a-fA-F]+)\}|u([0-9a-fA-F]{4})|([0-7]{1,3})|(\r\n|[\s\S]))/g,
  (_, x, braced, u, octal, c) => {
    const at = x ?? braced ?? u
    if (at !== undefined) { const n = parseInt(at, 16); return n <= 0x10ffff ? String.fromCodePoint(n) : '\ufffd' }
    if (octal !== undefined) return String.fromCharCode(parseInt(octal, 8))
    return ESCAPED[c] ?? c
  })

const lineOf = (text, at) => text.slice(0, at).split('\n').length

// The findings in one file's text: { line, what }. `file`, its path from the root with `/`,
// lets a relative path in it be followed.
export function lintText(src, file = '') {
  const strings = new Uint8Array(src.length)
  const code = mask(src, false, strings)
  const found = []
  for (const [what, re] of CHECKS) {
    re.lastIndex = 0
    for (let m; (m = re.exec(code));) if (!strings[m.index]) found.push({ line: lineOf(code, m.index), what })
  }
  // Each quoted string that starts in code, its escapes read: one of the names, a module, or a
  // path into server/test/?
  for (let k = 0; k < src.length; k++) {
    // A string starts at a quote in a string's place, after code or right after a `${`.
    if (!strings[k] || (k > 0 && strings[k - 1] && src.slice(k - 2, k) !== '${') || !`'"\``.includes(src[k])) continue
    let end = k + 1
    while (end < src.length && strings[end] && src[end] !== src[k]) { if (src[end] === '\\') end++; end++ }
    const name = decode(src.slice(k + 1, end))
    const line = lineOf(code, k)
    if (MODULES.test(name) && !SOCKETS[file]?.test(name)) found.push({ line, what: `the module ${name.startsWith('data:') ? 'data:' : name}` })
    else if (QUOTED.has(name)) found.push({ line, what: name === 'random' ? 'Math.random' : name === 'Function' ? 'Function(' : name })
    else if (name === 'constructor' && /\[\s*$/.test(code.slice(Math.max(0, k - 40), k))) found.push({ line, what: 'Function(' })
    else if (ELSEWHERE.test(name) && !NATIVE[file]?.test(name)) found.push({ line, what: 'a path to a file it does not read' })
    else if (file && name.startsWith('.') && `${path.posix.join(path.posix.dirname(file), name)}/`.startsWith(`${SKIP}/`)) found.push({ line, what: `a path into ${SKIP}/` })
  }
  return found.sort((a, b) => a.line - b.line || a.what.localeCompare(b.what))
}

// Every file under the roots of `root`, as paths relative to it with `/`.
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
      if (st.isDirectory()) { if (r !== SKIP) walk(r) } else if (st.isFile()) out.push(r)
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
    if (f === ONE_FILE || f.endsWith('.md')) continue
    if (!CODE.test(f) && !DATA.test(f)) { problems.push(`${f}:1: a file it cannot read outside ${ONE_FILE}`); continue }
    for (const { line, what } of lintText(fs.readFileSync(path.join(root, f), 'utf8'), f)) if (!TAKEN[f]?.has(what)) problems.push(`${f}:${line}: ${what} outside ${ONE_FILE}`)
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
  ['the module node:crypto', 'server/main.ts', "import { randomBytes } from 'node:crypto'"],
  ['the module crypto', 'server/main.ts', "import * as c from \"crypto\""],
  ['the module perf_hooks', 'client/src/lens.ts', "export { monitorEventLoopDelay } from 'perf_hooks'"],
  ['the module node:timers', 'server/main.ts', "import 'node:timers'"],
  ['the module node:timers/promises', 'server/main.ts', "export const p = import('node:timers/promises')"],
  ['the module timers', 'server/main.mjs', "const t = require('timers')"],
  ['the module node:vm', 'server/main.ts', "import vm from 'node:vm'"],
  ['the module node:inspector', 'server/main.ts', "import { Session } from 'node:inspector'"],
  ['the module inspector/promises', 'server/main.ts', "import { Session } from 'inspector/promises'"],
  ['the module worker_threads', 'client/src/lens.ts', "import { Worker } from 'worker_threads'"],
  ['the module node:child_process', 'server/main.ts', "import { execSync } from 'node:child_process'"],
  ['the module node:net', 'server/main.ts', "import net from 'node:net'"],
  ['the module net', 'client/src/lens.ts', "export const c = import('net')"],
  ['the module node:net', 'client/src/sub/node.ts', "import { connect } from 'node:net'"],
  ['the module node:crypto', 'client/src/node.ts', "import { randomBytes } from 'node:crypto'"],
  ['the module node:timers', 'client/src/node.ts', "import 'node:timers'"],
  ['Date', 'client/src/node.ts', 'export const t = Date.now()'],
  ['the module node:child_process', 'server/folder.ts', "import { fork } from 'node:child_process'"],
  ['the module cluster', 'server/main.ts', "export const c = import('cluster')"],
  ['the module node:wasi', 'server/main.ts', "import { WASI } from 'node:wasi'"],
  ['the module timers', 'server/main.ts', "export const m = { note: 'timers' }"],
  ['the module node:crypto', 'server/main.ts', "import x from /* a comment well past eighty characters, so a fixed look-back is too short */ 'node:crypto'"],
  ['the module node:perf_hooks', 'server/main.ts', "export const p = (process as any).getBuiltinModule('node:perf_hooks')"],
  // Escapes in a string are read before its text is named.
  ['Date', 'server/main.ts', "export const t = (globalThis as any)['D\\x61te'].now()"],
  ['Date', 'server/main.ts', "export const t = (globalThis as any)['D\\u0061te'].now()"],
  ['Date', 'server/main.ts', "export const t = (globalThis as any)['D\\141te'].now()"],
  ['Date', 'server/main.ts', "export const t = (globalThis as any)[`D\\u{61}te`].now()"],
  ['the module crypto', 'server/main.mjs', "const c = require('cr\\x79pto')"],
  // random, however Math is reached; Function as a value; more clocks and waits.
  ['Math.random', 'server/main.ts', 'const { a: { b }, random } = Math as any; export const r = random()'],
  ['Math.random', 'server/main.ts', 'const M = Math; export const r = M.random()'],
  ['Function(', 'server/main.ts', "export const f = Function.call(null, 'return 1')"],
  ['Function(', 'server/main.ts', 'const F = Function; export const f = F'],
  ['Function(', 'server/main.ts', "export const f = (async () => {}).constructor('return 1')"],
  ['Function(', 'server/main.ts', "export const f = (globalThis as any)['Function']('return 1')"],
  ['Function(', 'server/main.ts', "export const f = [Function][0]('return 1')"],
  ['Function(', 'server/main.ts', 'export const o = { f: Function }'],
  ['Function(', 'server/main.ts', 'export default Function'],
  ['Function(', 'server/main.ts', 'export const g = (h: (x: unknown) => unknown) => h(Function)'],
  ['Function(', 'server/main.ts', 'export type T = Function'],
  ['Function(', 'server/main.ts', "export const f = (g: any) => g?.constructor('return 1')"],
  ['Function(', 'server/main.ts', "export const f = (g: any) => (g.constructor)('return 1')"],
  ['Function(', 'server/main.ts', "export const f = (g: any) => g.constructor.call(null, 'return 1')"],
  ['Function(', 'server/main.ts', "export const f = (g: any) => g['constructor']('return 1')"],
  ['Date', 'server/main.ts', 'export const t = (globalThis as any)[`${\'Date\'}`].now()'],
  ['requestAnimationFrame', 'client/src/lens.ts', 'requestAnimationFrame(() => {})'],
  ['AbortSignal', 'server/main.ts', 'export const s = AbortSignal.timeout(10)'],
  ['Atomics', 'server/main.ts', 'export const w = (a: Int32Array) => Atomics.wait(a, 0, 0, 10)'],
  ['Atomics', 'server/main.ts', 'const { wait } = Atomics; export const w = wait'],
  ['timeline', 'client/src/lens.ts', "export const t = (d: any) => d['timeline'].currentTime"],
  ['PerformanceObserver', 'server/main.ts', 'export const o = new PerformanceObserver(() => {})'],
  ['createObjectURL', 'client/src/lens.ts', 'export const u = (b: Blob) => URL.createObjectURL(b)'],
  ['WeakRef', 'server/main.ts', 'export const w = new WeakRef({})'],
  ['FinalizationRegistry', 'client/src/lens.ts', 'export const r = new FinalizationRegistry(() => {})'],
  ['cpus', 'server/main.ts', 'export const c = (os: any) => os.cpus()[0].times'],
  ['mtimeMs', 'server/main.ts', 'export const m = (st: any) => st.mtimeMs'],
  ['the module data:', 'server/main.ts', "export const m = import('data:text/javascript,export default 1')"],
  ['the module crypto', 'server/package.json', '{ "imports": { "#c": "crypto" } }'],
  ['a path into server/test/', 'server/package.json', '{ "imports": { "#t": "./test/clock.js" } }'],
  ['a path to a file it does not read', 'server/main.cjs', "const c = require('./clock.md')"],
  ['a path to a file it does not read', 'server/main.ts', "export const a = new URL('../native/linux-x64/fero.node', import.meta.url)"],
  ['a path to a file it does not read', 'server/line.ts', "export const a = new URL('./clock.md', import.meta.url)"],
  ['a path to a file it does not read', 'server/line.ts', "export const a = new URL('../native/world.wasm', import.meta.url)"],
  ['a path to a file it does not read', 'server/test-world/core.ts', "export const a = new URL('../../native/linux-x64/fero.node', import.meta.url)"],
  ['Date', 'server/test-world/world.ts', 'export const t = Date.now()'],
  ['hrtime', 'server/test-world/clock.ts', 'export const t = process.hrtime.bigint()'],
  ['timeStamp', 'client/src/lens.ts', 'export const t = (e: Event) => e.timeStamp'],
  ['cpuUsage', 'server/main.ts', 'export const u = process.cpuUsage()'],
  ['timeline', 'client/src/lens.ts', 'export const t = (d: any) => d.timeline.currentTime'],
  ['a path into server/test/', 'server/main.ts', "import { t } from './test/clock.ts'"],
  // Where the code sits: inside a template's `${ }`, after a stray quote, in a regex's shadow.
  ['Date', 'server/main.ts', 'export const s = `at ${Date.now()}`'],
  ['Date', 'server/main.ts', 'export const s = `a${ "`" }b${Date.now()}`'],
  ['Date', 'server/main.ts', 'export const s = `a${`b${Date.now()}`}c`'],
  ['Date', 'server/main.ts', 'export function f(s: string) { return /"/.test(s) }\nexport const t = Date.now()'],
  ['Date', 'server/main.ts', "export const q = 'it\\'s'; export const t = Date.now()"],
  ['Date', 'server/main.ts', 'export function f(s: string, ok: boolean) { if (ok) /"/.test(s); return Date.now() }'],
  ['Date', 'server/main.ts', 'export function f(s: string) { return /"/.test(s) || Date.now() }'],
  ['Date', 'server/main.ts', 'export let i = 0; export const h = i++ / 2, q = "/"; export const t = Date.now()'],
  ['Date', 'server/main.ts', 'export let i = 2; export const h = i-- / 2, q = "/"; export const t = Date.now()'],
  ['Date', 'server/main.ts', 'export const h = Math.abs(4) / 2, q = "/"; export const t = Date.now()'],
  ['Date', 'server/main.ts', 'export const f = (n: number | null) => n! / 2 + /`/.source.length\nexport const t = Date.now()'],
  ['Date', 'server/main.ts', 'export function f(s: string) { while (s) /"/.test(s); return Date.now() }'],
  ['Date', 'server/main.ts', 'export function f(s: string) { for (;;) /"/.test(s); return Date.now() }'],
  ['Date', 'server/main.ts', 'export async function f(xs: any) { for await (const x of xs) /"/.test(x); return Date.now() }'],
  ['Date', 'server/main.cjs', 'function f(o) { with (o) /"/.test(s); return Date.now() }'],
  ['Date', 'server/main.ts', 'export const of = 4, h = of / 2, q = "/"\nexport const t = Date.now()'],
  ['Date', 'server/main.ts', 'export const s = `${ {a: 1}.a + Date.now() }`'],
  ['Date', 'server/main.ts', 'export const s = `a${ `b${1}` }c`; export const t = Date.now()'],
  ['Date', 'server/main.ts', 'export const s = `a${ `b${1}` + Date.now() }c`'],
  ['Date', 'server/main.ts', 'export const s = `a\\`b`; export const t = Date.now()'],
  ['Date', 'server/main.ts', 'export const r = /[/]"/; export const t = Date.now()'],
  // Where the file sits: every ending is read or fails; server/test/ and the one file are the
  // only ways out.
  ['Date', 'server/derive/mark.cts', 'export const t = Date.now()'],
  ['Date', 'server/derive/mark.mts', 'export const t = Date.now()'],
  ['Date', 'server/derive/mark.js', 'export const t = Date.now()'],
  ['Date', 'server/derive/mark.cjs', 'exports.t = Date.now()'],
  ['a file it cannot read', 'server/derive/mark.tsx', 'export const t = 1'],
  ['a file it cannot read', 'client/src/view.jsx', 'export const t = 1'],
  ['a file it cannot read', 'server/clock.txt', 'module.exports = Date.now()'],
  ['a file it cannot read', 'server/bin/run', '#!/usr/bin/env node\nconsole.log(Date.now())'],
  ['Date', 'client/src/sub/world.ts', 'export const t = Date.now()'],
  ['Date', 'server/testing/clock.ts', 'export const t = Date.now()'],
  ['Date', 'server/test.ts', 'export const t = Date.now()'],
  ['Date', 'server/derive/test/clock.ts', 'export const t = Date.now()'],
]
// Plants that must stay green: the one file, server/test/, comments, strings, longer names.
const LET_IN = [
  ['server/folder.ts', "import net from 'node:net'\nexport const n = net"],
  ['client/src/node.ts', "import net from 'node:net'\nimport { spawn } from 'child_process'\nimport { fork } from 'node:child_process'\nimport vm from 'node:vm'\nexport const n = [net, spawn, fork, vm]"],
  ['client/src/world.ts', 'export const t = Date.now() + Math.random() + performance.now()'],
  ['client/src/world.ts', 'export const r = new FinalizationRegistry(() => {})'],
  ['server/test-world/clock.ts', 'export const t = [Date, setTimeout, setInterval, setImmediate, performance, Math.random, crypto.randomUUID]'],
  ['server/test-world/core.ts', "export const a = new URL('../../native/world.wasm', import.meta.url)"],
  ['server/test/clock.ts', "import { setTimeout as wait } from 'node:timers/promises'; export const t = Date.now()"],
  ['server/main.ts', '// Date.now(), Math.random(), setTimeout\nexport const s = "Date.now() eval(x) Function(" + \'crypto box\''],
  ['server/main.ts', 'export const s = `Date ${"perform" + "ance"} uptime`'],
  ['server/main.ts', 'export const updated = 1, candidate = 2, setTimeoutMs = 3, myDate = 4, evaluate = 5, randomly = 6'],
  ['server/main.ts', "export const m = { from: 'node:crypto-ish', note: 'timer' }"],
  ['server/main.ts', 'export const isF = (x: unknown) => x instanceof Function'],
  ['server/main.ts', "export const n = (p: any) => [String(p.constructor), new p.constructor(), p.constructor === Object, read(p.constructor, 'name')]"],
  ['server/main.ts', "export const d = require('./data.json')"],
  ['server/main.ts', 'export const a = 6, b = a / 2 / 3, c = (a) / 2; let i = 1; i++; export const d = i-- / 2'],
  ['server/package.json', '{ "name": "x", "note": "Date.now()" }'],
  ['server/README.md', 'Date.now() and Math.random() are read only in world.ts.'],
  ['server/main.ts', "import { x } from './crypto.ts'"],
  ['server/line.ts', "export const a = [new URL('../native/linux-x64/fero.node', import.meta.url), new URL('../target/release/libfero_node.so', import.meta.url)]"],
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
      const before = fs.existsSync(path.join(FIXTURE, file)) ? fs.readFileSync(path.join(FIXTURE, file), 'utf8').split('\n').filter((l, k, a) => k < a.length - 1 || l).length : 0
      copyWith(dir, file, line)
      const got = lint(dir).problems
      // Named, alone, and on a line of the plant (a file it cannot read is named at its line 1).
      const lines = want === 'a file it cannot read' ? [1] : line.split('\n').map((_, k) => before + 1 + k)
      const named = got.filter(p => lines.some(l => p.startsWith(`${file}:${l}: ${want} outside`)))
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
    fs.mkdirSync(outside)
    fs.writeFileSync(path.join(outside, 'clock.ts'), 'export const t = Date.now()\n')
    fs.symlinkSync(outside, path.join(linked, 'server', 'linked'), 'dir')
    // A link back up makes a loop, which is read once.
    fs.symlinkSync(path.join(linked, 'server'), path.join(outside, 'loop'), 'dir')
    try {
      const got = lint(linked).problems
      if (!got.some(p => p.startsWith('server/linked/clock.ts:'))) missed.push('a clock read in a linked folder under server/ is not found')
      if (got.length !== 1) missed.push(`a loop of links is read more than once: ${got.join('; ')}`)
    } catch (e) { missed.push(`a loop of links stops the lint: ${e.message}`) }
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
