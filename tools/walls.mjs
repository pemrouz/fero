#!/usr/bin/env node
// The walls (server/DESIGN.md 1, gate 14): what server/, client/ and world/ may reach.
//
//   node tools/walls.mjs                 check the repo; ends "ok walls: ..."
//   node tools/walls.mjs --root <dir>    check a copy laid out like the repo
//   node tools/walls.mjs --selftest      plant each break in a small tree; every plant must
//                                        break its walls and no other, every allowed form
//                                        must pass, and the clean tree must pass
//
// The seven walls: the server page's four, the examples', the browser's and the client's own:
//   1. server/ and client/ never import world/, the test world; client/ never imports server/,
//      since a browser loads client/ alone; and no file but a test imports a test/ folder, since
//      tests are the world's own.
//   2. Only server/line.ts names the line: in server/, but its test/ folders, no other file puts
//      one in place (installLine, uninstallLine, by name or by taking line.ts whole) or loads
//      native code (a .node or .wasm file, a path into crates/, a loader), so the line has one
//      way in. An app's test world has another end for it: only server/test-world/core.ts names
//      `WebAssembly`, and only its world.ts puts that end in place (`standIn`, `setStage`), each
//      named besides only where it is made. Only server/index.ts imports that folder, and
//      types.ts its types. Only server/backing.ts imports `data`: the package, a path that leaves the repo,
//      or a client file that re-exports a name of data's that the server file takes.
//   3. Only client/src/world.ts reads a clock, a random source or a timer: the recorder page's
//      clock lint (tools/clock-lint.mjs), run here as it is.
//   4. Only four places ask whether a world is on: client/src/world.ts, which says; server/
//      line.ts, the line's install; server/open.ts, the open's binding check; and server/
//      test-world/world.ts, which begins an app's. No other file
//      names `worldOn`, and in those it is only called or imported; `binds`, the binding check,
//      is named only in world.ts, open.ts and test-world/world.ts. No file takes world.ts whole
//      (`import * as`, `import()`, `export *`, as types too), and none but test-world/world.ts
//      takes its `install` or `uninstall`. world/ and every test/ folder are the world's own and
//      left out.
//   5. An example imports only what a user's copy of it can (spec/SHELL.md 2.12): `node:`
//      built-ins, the package's entry on Node (`server/index.ts`), and files of its own folder,
//      each by one plain string, and names no loader. So the packed test can strip an example and
//      point that one path at the package. A check.ts may import `../lib.ts` too, what the checks
//      share. Every file under examples/ is .ts, .json or .md, none
//      a link, hidden or in node_modules; an example's own `.fero/` and `data/` folders, where its
//      servers keep their rows and which git leaves out, are not read.
//   6. A browser loads client/ alone (BUILD 2.1), so the import cone of client/src/web.ts, the
//      package's entry in a page, each import and import() by a path (an `import type` is taken away by a strip, and left out),
//      names no `node:` module or Node built-in, and no module of it has an `await` at its top
//      (outside every brace, and not in an `async` arrow on its own line): a browser's bundler
//      takes such a module whole, or fails at it. Node's half, `client/src/node.ts`, is reached
//      from live.ts and server/ only (spec/SHELL.md 2.12).
//   7. In client/src an import by a path stays in client/src; only data.ts imports `data`; a
//      Node built-in is imported by node.ts alone (`net`, `child_process`, and `v8` and `vm` for
//      what its process uses) and by rule-env.ts (`fs`), which a runner loads and no module
//      imports; only web.ts names `WebSocket`, a page's
//      half (spec/BROWSER.md 4), and no file another way out of a page, such as `fetch`, or holds
//      one's name as a string's whole text (`x['fetch']`); no file names
//      `WeakRef`, and only world.ts names `FinalizationRegistry`, for the line in development
//      (`link-ends.6`), since the collector never ends a link (`link-ends.1`).
//
// What it reads ("read" below; in server/ but its tests, the loaders are wall 2's): every file
// of server/ and client/. Each is .ts, .json or .md, in client/src .ts code alone; none is a
// link, hidden, or in node_modules (in world/ too). Each import names one plain string: a
// relative path of letters, digits and `. _ / @ : -` (Node reads a tab, a `%` or a `\` as
// another path) that lands in server/ or client/, or from a test in tools/ or debug/, whose own
// imports are followed (world/ is wall 1's; crates/ and outside the repo are wall 2's), a Node
// built-in, or `data`. No import() or require() takes a path made at
// run time, and an import laid out in a way not read here (`import{a}from`) is refused. No file
// but line.ts names a loader (Worker, SharedWorker, importScripts, createRequire,
// getBuiltinModule, dlopen, _linkedBinding, or process's binding and mainModule), and none of
// client/ names `require` or holds a loader's name as a string's whole text; globalThis, global,
// self, window and process are used only as `X.<name>`, and a built-in taken whole or by default
// only so. A name taken in an import counts as a name named. Code is read through rule-scan's
// `mask`, so a name in a comment or a string is no name.
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { builtinModules } from 'node:module'
import { fileURLToPath } from 'node:url'
import { spawnSync } from 'node:child_process'
import { mask } from './rule-scan.mjs'
import { lint as clockLint } from './clock-lint.mjs'

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const CHECKED = ['server', 'client']
const CODE = /\.(?:[cm]?[jt]s|[jt]sx)$/
const KEPT = /\.(?:json|md)$/
const WORLD_FILE = 'client/src/world.ts'
const LINE_FILE = 'server/line.ts'
const OPEN_FILE = 'server/open.ts'
const BACKING = 'server/backing.ts'
const EXAMPLES = 'examples'
/** Where an example's servers keep their rows: under `fero run`, and started by hand. */
const ROWS = ['.fero', 'data']
const EXAMPLES_LIB = `${EXAMPLES}/lib.ts`
const ENTRY = 'server/index.ts'
const TYPES = 'server/types.ts'
const BROWSER_ENTRY = 'client/src/web.ts'
// An app's test world, and its three files a rule names.
const STAGE = 'server/test-world'
const STAGE_WORLD = `${STAGE}/world.ts`, STAGE_CORE = `${STAGE}/core.ts`, STAGE_CLOCK = `${STAGE}/clock.ts`
const ASKS = new Set([WORLD_FILE, LINE_FILE, OPEN_FILE, STAGE_WORLD])
const BINDS = new Set([WORLD_FILE, OPEN_FILE, STAGE_WORLD])
// What puts a test world's ends in place, and each other file that may name it: where it is made.
const PUTS = { standIn: [LINE_FILE, STAGE_WORLD], setStage: ['server/shared.ts', STAGE_WORLD], WebAssembly: [STAGE_CORE] }
const CLIENT_SRC = 'client/src'
/** The built-ins a file of client/src may import; every other file there takes none. */
const CLIENT_BUILTINS = { 'client/src/node.ts': ['net', 'child_process', 'v8', 'vm'], 'client/src/rule-env.ts': ['fs'] }
const SOCKETS = ['WebSocket', 'WebSocketStream', 'XMLHttpRequest', 'EventSource', 'RTCPeerConnection', 'WebTransport', 'fetch']
/** What tells of the collector: world.ts alone may name the registry. */
const REGISTRY = 'FinalizationRegistry'
const COLLECTOR = ['WeakRef', REGISTRY]
const TEST = /^(?:server|client(?!\/src\/))\/(?:.*\/)?test\//
const BUILTIN = new Set(builtinModules)
const LOADERS = ['Worker', 'SharedWorker', 'importScripts', 'createRequire', 'getBuiltinModule', 'dlopen', '_linkedBinding']
const PROCESS_LOADERS = ['binding', 'mainModule']
/** The names client/ holds as no string's whole text, client/src the sockets' too: `x['createRequire']` names a loader. */
const SPELLED = new Set([...LOADERS, ...PROCESS_LOADERS, 'require'])
const GLOBALS = ['globalThis', 'global', 'self', 'window', 'process']

const under = (p, dir) => p !== null && (p === dir || p.startsWith(`${dir}/`))
const lineOf = (text, at) => text.slice(0, at).split('\n').length

// Every file under server/ and client/, as { files, bad }: the .ts files, and [file, why] for each
// file the walls do not read (a link, a hidden name, node_modules, code that is not .ts, any other
// kind). world/ is walked for links, hidden names and node_modules only.
export function sources(root) {
  const files = [], bad = []
  const walk = (rel, checked) => {
    for (const name of fs.readdirSync(path.join(root, rel))) {
      const r = `${rel}/${name}`
      const st = fs.lstatSync(path.join(root, r))
      if (st.isSymbolicLink()) bad.push([r, 'a link: the walls follow no link'])
      else if (name.startsWith('.')) bad.push([r, 'a hidden file or folder: the type check and the tests skip it'])
      else if (name === 'node_modules') bad.push([r, 'a node_modules folder: the walls read no package'])
      else if (st.isDirectory()) walk(r, checked)
      else if (!checked) continue
      else if (name.endsWith('.ts') && !/\.[cm]ts$/.test(name)) files.push(r)
      else if (CODE.test(name)) bad.push([r, 'code that is not .ts: server/ and client/ hold TypeScript as .ts'])
      else if (!KEPT.test(name)) bad.push([r, 'a file that is not .ts, .json or .md'])
      if (under(r, CLIENT_SRC) && st.isFile() && (KEPT.test(name) || name.endsWith('.d.ts'))) bad.push([r, `a file of ${CLIENT_SRC}/ that holds no code: a browser loads it as code alone`])
    }
  }
  for (const r of [...CHECKED, 'world']) if (fs.existsSync(path.join(root, r))) walk(r, r !== 'world')
  return { files: files.sort(), bad: bad.sort((x, y) => x[0].localeCompare(y[0])) }
}

// The end of the string that starts at `k` (its opening quote), or -1 when it is no plain
// literal (a template with `${`).
const stringEnd = (src, k) => {
  let end = k + 1
  while (end < src.length && src[end] !== src[k]) {
    if (src[end] === '\\') end++
    else if (src[k] === '`' && src[end] === '$' && src[end + 1] === '{') return -1
    end++
  }
  return end < src.length ? end : -1
}

// A list in braces, as [name, alias] pairs, quotes taken off a name, `type` taken off.
const pairs = list => list.split(',').map(n => n.trim().replace(/^type\s+/, '')).filter(Boolean).map(n => {
  const [name, alias] = n.split(/\s+as\s+/).map(x => x.trim().replace(/^(['"])(.*)\1$/s, '$2'))
  return [name, alias ?? name]
})

// A file's code, which places are strings, the text of each string (null for a
// template with a `${`), its imports, its export lists and where it loads a path made at run time:
// { code, strings, texts, imports, exports, defaults, runtime }. Each import is
// { spec, line, how, pairs, bound, span, reexport }: `how` is 'static', 'whole' (import * as,
// export *) or 'dynamic' (import(), require()); `pairs` the names in braces as [name, alias];
// `bound` its default or namespace binding; `span` where the statement stands in the code. `spec`
// is null for a path made at run time, and for any other string after a bare `from`: an import
// laid out in a way not read here (`import{a}from`, a brace in a name's quotes) is refused.
export function read(src) {
  const strings = new Uint8Array(src.length)
  const code = mask(src, false, strings)
  const imports = [], texts = []
  for (let k = 0; k < src.length; k++) {
    if (!strings[k] || (k > 0 && strings[k - 1]) || !`'"\``.includes(src[k])) continue
    const closes = stringEnd(src, k)
    texts.push({ text: closes < 0 ? null : src.slice(k + 1, closes), line: lineOf(code, k) })
    const before = code.slice(0, k)
    let how = '', m = null
    if ((m = /(?<![\w$.])(?:import|require)\s*\(\s*$/.exec(before))) how = 'dynamic'
    else if ((m = /(?<![\w$.])import\s+(?:type\s+)?(?:([\w$]+)\s*,\s*)?\*\s*as\s+([\w$]+)\s+from\s*$/.exec(before))) how = 'whole'
    else if ((m = /(?<![\w$.])export\s+(?:type\s+)?\*\s*(?:as\s+([\w$]+)\s+)?from\s*$/.exec(before))) how = 'whole'
    else if ((m = /(?<![\w$.])(?:import|export)\s+(?:type\s+)?(?:([\w$]+)\s*(?:,\s*)?)?(?:\{[^{}]*\}\s*)?from\s*$/.exec(before))) how = 'static'
    else if ((m = /(?<![\w$.])import\s*$/.exec(before))) how = 'static'
    else if ((m = /(?<![\w$.])from\s*$/.exec(before))) how = 'odd'
    if (!how) continue
    const end = how === 'odd' ? -1 : closes
    const spec = end < 0 ? null : src.slice(k + 1, end)
    const reexport = /^export/.test(m[0])
    const braces = /\{([^{}]*)\}\s*from\s*$/d.exec(before)
    const list = braces && braces.index >= m.index ? pairs(code.slice(braces.indices[1][0], braces.indices[1][1])) : []
    const named = /^(?:import|export)\s+(?:type\s+)?(?:\*\s*as\s+)?([\w$]+)/.exec(m[0])
    const bound = how === 'dynamic' || !named || named[1] === 'from' ? null : named[1]
    imports.push({ spec, line: lineOf(code, k), how, pairs: list, bound, span: [m.index, end < 0 ? k : end], reexport })
  }
  // Export lists with no `from`, and `export default <name>`.
  const exports = [...code.matchAll(/(?<![\w$.])export\s+(?:type\s+)?\{([^{}]*)\}(?!\s*from)/g)].flatMap(m => pairs(m[1]))
  const defaults = [...code.matchAll(/(?<![\w$.])export\s+default\s+([\w$]+)\s*(?:;|$)/gm)].map(m => m[1])
  // An import() or require() whose argument is not one plain string.
  const runtime = []
  for (const m of code.matchAll(/(?<![\w$.])(?:import|require)\s*\(/g)) {
    if (strings[m.index]) continue
    let j = m.index + m[0].length
    while (/\s/.test(src[j] ?? '')) j++
    const end = `'"\``.includes(src[j] ?? '') && strings[j] ? stringEnd(src, j) : -1
    let after = end + 1
    while (end >= 0 && /\s/.test(code[after] ?? '')) after++
    if (end < 0 || !/[),]/.test(code[after] ?? '')) runtime.push(lineOf(code, m.index))
  }
  return { code, strings, texts, imports, exports, defaults, runtime }
}

// Each place `word` stands as a name in code, not in a string: [index].
const names = (code, strings, word) => [...code.matchAll(new RegExp(`(?<![\\w$])${word.replace('$', '\\$')}(?![\\w$])`, 'g'))].map(m => m.index).filter(i => !strings[i])

// What a specifier is: { kind: 'path' | 'builtin' | 'data' | 'bad', to, why }. A path's `to` is
// where it lands from the root, through links, or null when it leaves the repo.
function resolve(root, file, spec) {
  if (spec === null) return { kind: 'bad', why: 'a path made at run time, or in a form not read here (write `import { a } from \'./b.ts\'`)' }
  if (/[^\w./@:#-]/.test(spec)) return { kind: 'bad', why: `${JSON.stringify(spec)}, with a character no plain path has` }
  if (spec === '.' || spec === '..' || spec.startsWith('./') || spec.startsWith('../')) {
    if (spec.includes('#')) return { kind: 'bad', why: `${spec}, with a \`#\`` }
    const realRoot = fs.realpathSync(root)
    let at = path.resolve(realRoot, path.dirname(file), spec)
    try { at = fs.realpathSync(at) } catch { /* not there: where it would land */ }
    const rel = path.relative(realRoot, at).split(path.sep).join('/')
    return { kind: 'path', to: rel === '..' || rel.startsWith('../') || path.isAbsolute(rel) ? null : rel }
  }
  if (spec.startsWith('node:') || BUILTIN.has(spec)) return { kind: 'builtin' }
  if (spec === 'data' || spec.startsWith('data/')) return { kind: 'data' }
  return { kind: 'bad', why: `${spec}, which is no relative path, Node built-in or \`data\`` }
}

// The walls over `root`: { files, problems }, each problem "wall N: file:line: what" or
// "read: file:line: what".
export function walls(root) {
  const { files, bad } = sources(root)
  const problems = []
  const say = (wall, file, line, what) => problems.push(`${typeof wall === 'number' ? `wall ${wall}` : wall}: ${file}:${line}: ${what}`)
  for (const [f, why] of bad) say('read', f, 1, why)
  const cache = new Map()
  const parsed = f => {
    if (!cache.has(f)) {
      let src = null
      try { src = fs.readFileSync(path.join(root, f), 'utf8') } catch { src = null }
      cache.set(f, src === null ? null : read(src))
    }
    return cache.get(f)
  }
  // The names a file exports that carry `data`: '*' for all of them.
  const dataNames = new Map()
  const exportsOfData = f => {
    if (dataNames.has(f)) return dataNames.get(f)
    const out = new Set()
    dataNames.set(f, out)
    const me = parsed(f)
    if (me === null) return out
    const locals = new Set()
    for (const i of me.imports) {
      const r = resolve(root, f, i.spec)
      const isData = r.kind === 'data' || (r.kind === 'path' && r.to === null)
      const inner = !isData && r.kind === 'path' && r.to !== null && CODE.test(r.to) ? exportsOfData(r.to) : new Set()
      if (!i.reexport) {
        if (isData) { for (const [, alias] of i.pairs) locals.add(alias); if (i.bound) locals.add(i.bound) }
        continue
      }
      if (i.how === 'whole' && i.bound === null) { if (isData) out.add('*'); else for (const n of inner) out.add(n) }
      else if (i.how === 'whole') { if (isData || inner.size) out.add(i.bound) }
      else for (const [name, alias] of i.pairs) if (isData || inner.has(name) || inner.has('*')) out.add(alias)
    }
    for (const [name, alias] of me.exports) if (locals.has(name)) out.add(alias)
    for (const name of me.defaults) if (locals.has(name)) out.add('default')
    return out
  }
  // What a tool, or a file of the debugger's, reaches past tools/, debug/ and Node's built-ins, following those two only: [{ to, why }],
  // `to` a file it lands on, or `why` it cannot be followed.
  const reached = (from, seen = new Set()) => {
    if (seen.has(from)) return []
    seen.add(from)
    const me = parsed(from)
    if (me === null) return []
    const out = me.runtime.map(l => ({ why: `${from}:${l} loads a path made at run time` }))
    for (const i of me.imports) {
      const r = resolve(root, from, i.spec)
      if (r.kind === 'bad') out.push({ why: `${from}:${i.line} imports ${r.why}` })
      else if (r.kind === 'data' || (r.kind === 'path' && r.to === null)) out.push({ why: `${from}:${i.line} imports ${i.spec}` })
      else if (r.kind === 'path' && (under(r.to, 'tools') || under(r.to, 'debug'))) out.push(...reached(r.to, seen))
      else if (r.kind === 'path') out.push({ to: r.to })
    }
    return out
  }
  for (const f of files) {
    const me = parsed(f)
    const test = TEST.test(f)
    const inServer = under(f, 'server'), inClient = under(f, 'client')
    const product = inServer && !test
    const loader = product ? 2 : 'read'
    const { code, strings } = me
    for (const line of me.runtime) say('read', f, line, 'loads a path made at run time: an import() or require() takes one plain string')
    const taken = new Map() // name -> line, of every name taken in an import
    for (const i of me.imports) {
      const { spec, line, how } = i
      const r = resolve(root, f, spec)
      if (r.kind === 'bad') { say('read', f, line, `imports ${r.why}: the walls cannot follow it`); continue }
      for (const [n] of i.pairs) { if (n.includes('\\')) say('read', f, line, `takes a name with an escape, ${n}`); if (!taken.has(n)) taken.set(n, line) }
      const to = r.kind === 'path' ? r.to : null
      const took = i.pairs.map(([n]) => n)
      // Wall 1.
      if (under(to, 'world')) say(1, f, line, `imports ${spec}, in world/`)
      if (inClient && under(to, 'server')) say(1, f, line, `imports ${spec}, in server/`)
      if (!test && to !== null && TEST.test(to)) say(1, f, line, `imports ${spec}, in a test folder: tests are the world's own`)
      if (!test && under(to, STAGE) && !under(f, STAGE) && f !== ENTRY && !(f === TYPES && /^import\s+type\b/.test(me.code.slice(i.span[0])))) say(2, f, line, `imports ${spec}: only ${ENTRY} gives an app its test world`)
      // Where an import may land: a test may also use a tool, or what the debugger reads and writes
      // bytes with, which rests on client/ and server/; their imports are followed.
      if (test && (under(to, 'tools') || under(to, 'debug'))) {
        for (const hop of reached(to)) {
          if (hop.to && under(hop.to, 'world')) say(1, f, line, `reaches ${hop.to}, in world/, through ${to}`)
          else if (hop.to && under(to, 'debug') && (under(hop.to, 'client') || inServer && under(hop.to, 'server'))) continue
          else say('read', f, line, `uses ${to}, which ${hop.why ?? `reaches ${hop.to}`}: a tool a test uses reaches only tools/ and Node`)
        }
      } else if (to !== null && !under(to, 'server') && !under(to, 'client') && !under(to, 'world') && !(under(to, 'crates') && inServer)) {
        say('read', f, line, `imports ${spec}, outside server/ and client/: the walls follow no file there`)
      }
      // Wall 7, what a file of client/src imports.
      if (under(f, CLIENT_SRC)) {
        if (r.kind === 'data' && f !== `${CLIENT_SRC}/data.ts`) say(7, f, line, `imports ${spec}, \`data\`, outside ${CLIENT_SRC}/data.ts`)
        if (r.kind === 'path' && (to === null || (under(to, 'client') && !under(to, CLIENT_SRC) && !TEST.test(to)))) say(7, f, line, `imports ${spec}, outside ${CLIENT_SRC}/`)
        if (r.kind === 'builtin' && !(CLIENT_BUILTINS[f] ?? []).includes(spec.replace(/^node:/, ''))) say(7, f, line, `imports ${spec}, a Node built-in`)
      }
      // Wall 2.
      if (inClient && /\.(?:node|wasm)$/.test(spec)) say(2, f, line, `loads native code, ${spec}, outside ${LINE_FILE}`)
      if (product && f !== LINE_FILE) {
        if (/\.(?:node|wasm)$/.test(spec) || under(to, 'crates')) say(2, f, line, `loads native code, ${spec}, outside ${LINE_FILE}`)
        if (to === LINE_FILE && how !== 'static') say(2, f, line, `takes ${LINE_FILE} whole, which reaches its install`)
        for (const n of took) if (n === 'installLine' || n === 'uninstallLine') say(2, f, line, `takes \`${n}\`, outside ${LINE_FILE}`)
      }
      if (product && f !== BACKING) {
        if (r.kind === 'data' || (r.kind === 'path' && to === null)) say(2, f, line, `imports ${spec}, \`data\`, outside ${BACKING}`)
        else if (under(to, 'client') && CODE.test(to)) {
          const carried = exportsOfData(to)
          const wants = how !== 'static' ? (carried.size > 0) : carried.has('*') ? took.length > 0 || i.bound !== null : took.some(n => carried.has(n)) || (i.bound !== null && carried.has('default'))
          if (wants) say(2, f, line, `imports ${spec}, which re-exports \`data\`, outside ${BACKING}`)
        }
      }
      // Wall 4.
      if (to === WORLD_FILE && !test && f !== WORLD_FILE) {
        if (how !== 'static') say(4, f, line, `takes ${WORLD_FILE} whole`)
        for (const n of took) if (f !== STAGE_WORLD && (n === 'install' || n === 'uninstall')) say(4, f, line, `takes \`${n}\` from ${WORLD_FILE}, which only world/, ${STAGE_WORLD} and tests may`)
      }
      // A built-in taken whole or by default is used only as `X.<name>`.
      if (r.kind === 'builtin' && i.bound !== null) {
        for (const at of names(code, strings, i.bound)) {
          if (at >= i.span[0] && at <= i.span[1]) continue
          if (!/^\s*(?:\?\.|\.)\s*[A-Za-z_$]/.test(code.slice(at + i.bound.length))) say(loader, f, lineOf(code, at), `uses \`${i.bound}\`, a built-in taken whole, as anything but \`${i.bound}.<name>\``)
        }
      }
    }
    // Each place a word is named: in code, or taken in an import.
    const uses = word => [...names(code, strings, word).map(at => ({ at, line: lineOf(code, at) })), ...(taken.has(word) ? [{ at: -1, line: taken.get(word) }] : [])]
    if (f !== LINE_FILE) {
      for (const w of LOADERS) for (const u of uses(w)) say(loader, f, u.line, `names \`${w}\`, which loads code by a path the walls cannot read`)
      for (const m of code.matchAll(new RegExp(`(?<![\\w$])process\\s*(?:\\?\\.|\\.)\\s*(${PROCESS_LOADERS.join('|')})(?![\\w$])`, 'g'))) {
        if (!strings[m.index]) say(loader, f, lineOf(code, m.index), `names \`process.${m[1]}\`, which loads code by a path the walls cannot read`)
      }
      for (const g of GLOBALS) {
        for (const at of names(code, strings, g)) {
          if (f !== STAGE_CLOCK && !/^\s*(?:\?\.|\.)\s*[A-Za-z_$]/.test(code.slice(at + g.length))) say(loader, f, lineOf(code, at), `uses \`${g}\` as anything but \`${g}.<name>\`, which reaches a loader by any name`)
        }
      }
    }
    // In client/, no loader by a name held as a string, nor by any other road to `require`.
    if (inClient) {
      for (const { text, line } of me.texts) if (SPELLED.has(text)) say('read', f, line, `holds '${text}', a loader's name, as a string: \`x['${text}']\` reaches it`)
      for (const u of uses('require')) say('read', f, u.line, 'names `require`: a module is loaded by an import')
    }
    // Wall 7, what a file of client/src names.
    if (under(f, CLIENT_SRC)) {
      for (const w of SOCKETS) if (f !== BROWSER_ENTRY || w !== 'WebSocket') for (const u of uses(w)) say(7, f, u.line, `names \`${w}\`, a way out of a page: ${BROWSER_ENTRY} alone has one, \`WebSocket\``)
      for (const { text, line } of me.texts) if (SOCKETS.includes(text)) say(7, f, line, `holds '${text}', a socket's name, as a string: \`x['${text}']\` reaches it`)
      for (const w of COLLECTOR) if (f !== WORLD_FILE || w !== REGISTRY) for (const u of uses(w)) say(7, f, u.line, `names \`${w}\`: the collector never ends a link`)
    }
    if (product && f !== LINE_FILE) {
      for (const w of ['installLine', 'uninstallLine']) for (const u of uses(w)) if (u.at >= 0) say(2, f, u.line, `names \`${w}\` outside ${LINE_FILE}`)
    }
    if (!test) for (const [w, may] of Object.entries(PUTS)) if (!may.includes(f)) for (const u of uses(w)) say(2, f, u.line, `names \`${w}\`, which only ${may.at(-1)} puts to use`)
    if (!test) {
      for (const [word, allowed] of [['worldOn', ASKS], ['binds', BINDS]]) {
        for (const u of uses(word)) {
          if (!allowed.has(f)) { say(4, f, u.line, `names \`${word}\`, ${word === 'worldOn' ? 'asking whether a world is on' : 'the open\'s binding check'}`); continue }
          if (f === WORLD_FILE || u.at < 0 || (f === STAGE_WORLD && word === 'binds')) continue
          // Where it may be named, it is called or imported, never handed on.
          const called = /^\s*\(/.test(code.slice(u.at + word.length))
          const imported = /(?<![\w$.])import\s+(?:type\s+)?\{[^{}]*$/.test(code.slice(0, u.at))
          if (!called && !imported) say(4, f, u.line, `hands \`${word}\` on: where it may be named, it is only called or imported`)
        }
      }
    }
  }
  // Wall 3: the clock lint, as it is.
  for (const p of clockLint(root).problems) problems.push(`wall 3: ${p}`)
  // Wall 5: the examples.
  const shown = []
  const walkExamples = (rel, depth) => {
    for (const name of fs.readdirSync(path.join(root, rel))) {
      const r = `${rel}/${name}`
      const st = fs.lstatSync(path.join(root, r))
      if (st.isSymbolicLink()) say(5, r, 1, 'a link: the walls follow no link')
      else if (depth === 1 && st.isDirectory() && ROWS.includes(name)) continue
      else if (name.startsWith('.')) say(5, r, 1, 'a hidden file or folder')
      else if (name === 'node_modules') say(5, r, 1, 'a node_modules folder')
      else if (st.isDirectory()) walkExamples(r, depth + 1)
      else if (name.endsWith('.ts') && !/\.[cm]ts$/.test(name)) shown.push(r)
      else if (!KEPT.test(name)) say(5, r, 1, 'a file that is not .ts, .json or .md')
    }
  }
  if (fs.existsSync(path.join(root, EXAMPLES))) walkExamples(EXAMPLES, 0)
  for (const f of shown.sort()) {
    const me = parsed(f)
    const own = path.posix.dirname(f)
    for (const line of me.runtime) say(5, f, line, 'loads a path made at run time')
    for (const i of me.imports) {
      const r = resolve(root, f, i.spec)
      if (r.kind === 'builtin' && i.spec.startsWith('node:')) continue
      if (r.kind === 'path' && r.to === EXAMPLES_LIB && path.posix.basename(f) === 'check.ts') continue
      if (r.kind === 'path' && (r.to === ENTRY || (r.to !== null && path.posix.dirname(r.to) === own && own !== EXAMPLES))) continue
      say(5, f, i.line, `imports ${i.spec ?? 'what the walls cannot read'}: an example imports only node: built-ins, ../../${ENTRY} and its own folder's files`)
    }
    for (const w of LOADERS) for (const at of names(me.code, me.strings, w)) say(5, f, lineOf(me.code, at), `names \`${w}\`, which loads code by a path the walls cannot read`)
  }
  // Wall 6: the browser's cone, from client/src/web.ts.
  if (fs.existsSync(path.join(root, 'client'))) {
    if (!fs.existsSync(path.join(root, BROWSER_ENTRY))) say(6, BROWSER_ENTRY, 1, 'is not there: the browser\'s cone starts here')
    const seen = new Set()
    const walk = (f) => {
      if (seen.has(f)) return
      seen.add(f)
      const me = parsed(f)
      if (me === null) return
      // An `await` at the top of the module: brace depth 0, and no `async` before it on its line.
      let depth = 0
      for (let at = 0; at < me.code.length; at++) {
        const c = me.code[at]
        if (me.strings[at]) continue
        if (c === '{') depth++
        else if (c === '}') depth--
        else if (depth === 0 && me.code.startsWith('await', at) && !/[\w$.]/.test(me.code[at - 1] ?? ' ') && !/[\w$]/.test(me.code[at + 5] ?? ' ')) {
          const from = me.code.lastIndexOf('\n', at) + 1
          if (!/(?<![\w$.])async(?![\w$])/.test(me.code.slice(from, at))) say(6, f, lineOf(me.code, at), 'has an `await` at the top of the module: a browser\'s bundler fails at it')
        }
      }
      for (const i of me.imports) {
        if (/^(?:import|export)\s+type\b/.test(me.code.slice(i.span[0]))) continue
        const r = resolve(root, f, i.spec)
        if (r.kind === 'builtin') say(6, f, i.line, `imports ${i.spec}, a Node built-in, in the browser's cone`)
        else if (r.kind === 'path' && r.to !== null && under(r.to, 'client') && !TEST.test(r.to) && r.to.endsWith('.ts')) walk(r.to)
      }
    }
    if (fs.existsSync(path.join(root, BROWSER_ENTRY))) walk(BROWSER_ENTRY)
  }
  return { files, examples: shown, problems }
}

function report(root, label) {
  const { files, examples, problems } = walls(root)
  console.log(`walls: ${label}: ${files.length} .ts file${files.length === 1 ? '' : 's'} under ${CHECKED.join('/ and ')}/, ${examples.length} under ${EXAMPLES}/`)
  if (problems.length) {
    console.log(`\nFAILED walls: ${problems.length} problem${problems.length === 1 ? '' : 's'}`)
    for (const p of problems.slice(0, 60)) console.log('  - ' + p)
    return 1
  }
  console.log(`\nok walls: ${files.length + examples.length} file${files.length + examples.length === 1 ? '' : 's'}, walls 1 to 7 hold`)
  return 0
}

// --selftest: a small clean tree, then one plant at a time. A plant is [walls, the file the
// problems name, { file: text to add, or { link } }]: it must break those walls, each at least
// once, and nothing else. An allowed form is [what, { file: text }]: the tree must stay clean.
const CLEAN = {
  'client/src/world.ts': 'export const worldOn = (): boolean => false\nexport const install = (): void => {}\nexport const uninstall = (): void => {}\nexport const now = (): number => 0\n',
  'client/src/lens.ts': "import { now } from './world.ts'\nexport const t = now()\n",
  'client/src/index.ts': "export { t } from './lens.ts'\n",
  'client/src/web.ts': "export { t } from './index.ts'\nexport const dial = (to: string): unknown => new WebSocket(to)\n",
  'server/line.ts': "import { worldOn } from '../client/src/world.ts'\nexport const installLine = (): void => { if (!worldOn()) throw new Error('no') }\nexport const uninstallLine = (): void => {}\nexport const standIn = (): void => {}\nexport const line = (): number => 0\n",
  'server/open.ts': "import { worldOn, now } from '../client/src/world.ts'\nexport const bound = (): boolean => worldOn() && now() >= 0\n",
  'server/backing.ts': "import { $ } from 'data'\nexport const b = $\n",
  'server/main.ts': "import { line } from './line.ts'\n// installLine, worldOn and Date.now() in a comment are no names\nexport const s = ['worldOn installLine', `${'installLine'}`, line()]\n",
  'server/test-world/world.ts': "import { install, uninstall, worldOn } from '../../client/src/world.ts'\nimport { standIn } from '../line.ts'\nexport const world = (): void => { if (worldOn()) uninstall(); else install(); standIn() }\n",
  'server/test-world/core.ts': 'export const m = (b: never): unknown => new WebAssembly.Module(b)\n',
  'server/test-world/clock.ts': 'export const on = [globalThis]\n',
  'server/index.ts': "export { world } from './test-world/world.ts'\n",
  'server/types.ts': "import type { world } from './test-world/world.ts'\nexport type W = typeof world\n",
  'server/test/line.test.ts': "import { installLine } from '../line.ts'\nimport { install, uninstall } from '../../client/src/world.ts'\nexport const t = [installLine, install, uninstall]\n",
  'client/test/world.test.ts': "import { worldOn, install } from '../src/world.ts'\nexport const t = [worldOn(), install]\n",
  'world/run.ts': "import { install } from '../client/src/world.ts'\nimport { installLine } from '../server/line.ts'\nexport const r = [install, installLine]\n",
}
const W = WORLD_FILE
const PLANTS = [
  // Wall 1, by every road an import takes.
  [[1], 'server/main.ts', { 'server/main.ts': "import { r } from '../world/run.ts'" }],
  [[1], 'server/test/x.test.ts', { 'server/test/x.test.ts': "import { r } from '../../world/run.ts'" }],
  [[1], 'client/src/lens.ts', { 'client/src/lens.ts': "export const r = import('../../world/run.ts')" }],
  [[1], 'client/src/lens.ts', { 'client/src/lens.ts': 'export const r = import(`../../world/run.ts`)' }],
  [[1], 'client/src/lens.ts', { 'client/src/lens.ts': "import { installLine } from '../../server/line.ts'" }],
  [[1], 'client/src/lens.ts', { 'client/src/lens.ts': "export const m = import('../../server/main.ts')" }],
  [[1], 'client/test/x.test.ts', { 'client/test/x.test.ts': "import '../../server/main.ts'" }],
  [[1], 'client/src/lib/x.ts', { 'client/src/lib/x.ts': "export * from '../../../world/run.ts'" }],
  [[1], 'server/main.ts', { 'server/main.ts': `import { r } from${' '.repeat(700)}'../world/run.ts'` }],
  [[1], 'server/main.ts', { 'server/main.ts': `export const r = import(${' '.repeat(700)}'../world/run.ts')` }],
  [[1], 'server/main.ts', { 'server/main.ts': `import { r } from /*${'x'.repeat(700)}*/ '../world/run.ts'` }],
  [['read', 1], 'client/test/x.test.ts', { 'client/test/x.test.ts': "export const r = () => require('../../world/run.ts')" }],
  [[1], 'server/test/x.test.ts', { 'server/test/x.test.ts': "export const r = () => require('../../world/run.ts')" }],
  [[1], 'client/src/test/x.ts', { 'client/src/test/x.ts': "import { t } from '../../test/world.test.ts'" }],
  [[1], 'server/test/x.test.ts', { 'server/test/x.test.ts': "import '../../../@ROOT@/world/run.ts'" }],
  [[1], 'client/test/x.test.ts', { 'tools/w': { link: '../world' }, 'client/test/x.test.ts': "import '../../tools/w/run.ts'" }],
  [[1], 'client/test/x.test.ts', { 'tools/a.mjs': "export * from './b.mjs'", 'tools/b.mjs': "export * from '../world/run.ts'", 'client/test/x.test.ts': "import '../../tools/a.mjs'" }],
  [[1], 'server/line.ts', { 'server/line.ts': "import '../world/run.ts'" }],
  [[1], 'client/src/lens.ts', { 'client/src/lens.ts': "import '../test/world.test.ts'" }],
  [[1], 'server/main.ts', { 'server/x/test/h.ts': "export { installLine as put } from '../../line.ts'", 'server/main.ts': "import { put } from './x/test/h.ts'" }],
  // Wall 1's roads laid out as the reader does not know, each refused as unread.
  ...["import{r}from'../../world/run.ts'", "export*from '../../world/run.ts'", "import \u00e9 from '../../world/run.ts'", "import { 'a}' as a } from '../../world/run.ts'"].map(text => [['read'], 'client/src/lens.ts', { 'client/src/lens.ts': text }]),
  // Wall 2.
  [[2], 'server/main.ts', { 'server/main.ts': "import { standIn } from './line.ts'" }],
  [[2], 'server/open.ts', { 'server/open.ts': 'export const go = (s: never) => setStage(s)' }],
  [[2], 'server/line.ts', { 'server/line.ts': 'export const m = (b: never) => new WebAssembly.Module(b)' }],
  [[2], 'client/src/lens.ts', { 'client/src/lens.ts': 'export const m = (b: never) => new WebAssembly.Module(b)' }],
  [[2], 'server/main.ts', { 'server/main.ts': "import { world } from './test-world/world.ts'" }],
  [[2], 'server/types.ts', { 'server/types.ts': "import { world } from './test-world/world.ts'" }],
  [[2], 'server/test-world/world.ts', { 'server/test-world/world.ts': 'export const g = [globalThis]' }],
  [[2], 'server/main.ts', { 'server/main.ts': 'export const go = (l: never) => installLine(l)' }],
  [[2], 'server/run.ts', { 'server/run.ts': "import { uninstallLine } from './line.ts'" }],
  [[2], 'server/main.ts', { 'server/main.ts': "import { 'installLine' as put } from './line.ts'" }],
  [[2], 'server/main.ts', { 'server/main.ts': "import * as L from './line.ts'" }],
  [[2], 'server/main.ts', { 'server/main.ts': "export * from './line.ts'" }],
  [[2], 'server/main.ts', { 'server/main.ts': "export const L = import('./line.ts')" }],
  [[2, 3], 'server/main.ts', { 'server/main.ts': "import addon from './fero.node'" }],
  [[2], 'server/main.ts', { 'server/main.ts': "import { go } from '../crates/wasm/pkg/fero.js'" }],
  [[2], 'server/main.ts', { 'server/main.ts': "export const d = (p: any) => p.dlopen({}, 'x')" }],
  [[2], 'server/main.ts', { 'server/main.ts': "import { createRequire } from 'node:module'" }],
  [[2], 'server/main.ts', { 'server/main.ts': "import { getBuiltinModule } from 'node:process'" }],
  [[2], 'server/main.ts', { 'server/main.ts': 'export const p = process' }],
  [[2], 'server/main.ts', { 'server/main.ts': "export const d = (process as any).dl" }],
  [[2], 'server/main.ts', { 'server/main.ts': "export const g = Reflect.get(globalThis, 'x')" }],
  [[2], 'server/main.ts', { 'server/main.ts': "export const d = process['dl' + 'open']" }],
  [[2], 'server/main.ts', { 'server/main.ts': "import { 'createRequire' as c } from 'node:module'" }],
  [[2], 'server/main.ts', { 'server/main.ts': "import { 'dlopen' as d } from 'node:process'" }],
  [[2], 'server/main.ts', { 'server/main.ts': "import * as M from 'node:module'\nexport const r = M['create' + 'Require']" }],
  [[2], 'server/main.ts', { 'server/main.ts': 'export const m = process.mainModule' }],
  [[2], 'server/main.ts', { 'server/main.ts': "import { 'uninstallLine' as u } from './line.ts'" }],
  [[2], 'server/latest/x.ts', { 'server/latest/x.ts': "import { installLine } from '../line.ts'" }],
  [[2], 'server/backing.ts', { 'server/backing.ts': 'export const p = process' }],
  [[2], 'server/open.ts', { 'server/open.ts': "import { installLine } from './line.ts'" }],
  [[2], 'server/main.ts', { 'client/src/data.ts': "import { $ } from 'data'\nexport { $ }", 'server/main.ts': "import { $ } from '../client/src/data.ts'" }],
  [[2], 'server/main.ts', { 'client/src/data.ts': "import D from 'data'\nexport default D", 'server/main.ts': "import D from '../client/src/data.ts'" }],
  [[2], 'server/main.ts', { 'client/src/data.ts': "export * as d from 'data'", 'server/main.ts': "import { d } from '../client/src/data.ts'" }],
  [[2], 'server/main.ts', { 'server/main.ts': "import { $ } from 'data'" }],
  [[2], 'server/bad.ts', { 'server/bad.ts': "import { $ } from 'data'" }],
  [[2], 'server/items.ts', { 'server/items.ts': "export { mount } from 'data/seam'" }],
  [[2], 'server/run.ts', { 'server/run.ts': "import * as data from '../../data/api/index.ts'" }],
  [[2], 'server/main.ts', { 'client/src/data.ts': "export { $ } from 'data'", 'server/main.ts': "import { $ } from '../client/src/data.ts'" }],
  [[2], 'server/main.ts', { 'client/src/data.ts': "export * from 'data'", 'client/src/more.ts': "export * from './data.ts'", 'server/main.ts': "import { $ } from '../client/src/more.ts'" }],
  [[2], 'server/main.ts', { 'client/lib/data.ts': "export * from '../../../data/api/index.ts'", 'server/main.ts': "import { $ } from '../client/lib/data.ts'" }],
  [['read'], 'server/main.ts', { 'tools/a.mjs': "export * from 'data'", 'server/main.ts': "import '../tools/a.mjs'" }],
  [['read'], 'server/main.ts', { 'tools/b.mjs': 'export const b = 1', 'server/main.ts': "import { b } from '../tools/b.mjs'" }],
  [['read'], 'client/src/lens.ts', { 'tools/a.mjs': "export * from '../world/run.ts'", 'client/src/lens.ts': "import '../../tools/a.mjs'" }],
  // Wall 3.
  [[3], 'server/main.ts', { 'server/main.ts': 'export const t = Date.now()' }],
  [[3], 'client/src/lens.ts', { 'client/src/lens.ts': 'export const r = Math.random()' }],
  // Wall 4.
  [[4], 'server/main.ts', { 'server/main.ts': `import { worldOn } from '../${W}'` }],
  [[4], 'server/main.ts', { 'server/main.ts': 'declare const worldOn: () => boolean\nexport const w = worldOn()' }],
  [[4], 'server/open.ts', { 'server/open.ts': 'export { worldOn as on }' }],
  [[4], 'server/line.ts', { 'server/line.ts': 'export const on = worldOn' }],
  [[4], 'server/main.ts', { 'server/main.ts': `import { binds } from '../${W}'` }],
  [[4], 'client/src/lens.ts', { 'client/src/lens.ts': 'declare const binds: (n: string) => boolean\nexport const b = binds(\'x\')' }],
  [[4], 'server/main.ts', { 'server/main.ts': `import { install,${' '.repeat(700)}} from '../${W}'` }],
  [[4], 'server/main.ts', { 'server/main.ts': `import { install /* put */ } from '../${W}'` }],
  [[4], 'server/main.ts', { 'server/main.ts': `import {\n  now,\n  uninstall // away\n} from '../${W}'` }],
  [[4], 'client/src/re.ts', { 'client/src/re.ts': "export type * from './world.ts'" }],
  [[4], 'server/main.ts', { 'server/main.ts': `import { 'worldOn' as on } from '../${W}'` }],
  [[4], 'client/src/lens.ts', { 'client/src/lens.ts': "export { worldOn as on } from './world.ts'" }],
  [[4], 'client/src/lens.ts', { 'client/src/lens.ts': "import * as w from './world.ts'" }],
  [[4], 'client/src/lens.ts', { 'client/src/lens.ts': "import type * as V from './world.ts'" }],
  [[4], 'client/src/lens.ts', { 'client/src/lens.ts': "import def, * as w from './world.ts'" }],
  [[4], 'client/src/lens.ts', { 'client/src/lens.ts': "export type W = typeof import('./world.ts')" }],
  [[4], 'client/src/re.ts', { 'client/src/re.ts': "export * from './world.ts'" }],
  [[4], 'client/src/re.ts', { 'client/src/re.ts': "export * as w from './world.ts'" }],
  [[4], 'server/run.ts', { 'server/run.ts': `export const w = import('../${W}')` }],
  [[4], 'server/main.ts', { 'server/main.ts': `import { install } from '../${W}'` }],
  [[4], 'server/main.ts', { 'server/main.ts': `import { install as go } from '../${W}'` }],
  [[4], 'server/main.ts', { 'server/main.ts': `import { type install } from '../${W}'` }],
  [[4], 'server/main.ts', { 'server/main.ts': `import { 'install' as put } from '../${W}'` }],
  [[4], 'client/src/lens.ts', { 'client/src/lens.ts': "import { now, uninstall } from './world.ts'" }],
  [[4], 'server/open.ts', { 'server/open.ts': `import * as w from '../${W}'` }],
  [[4], 'server/open.ts', { 'server/open.ts': `import { install, uninstall } from '../${W}'` }],
  [[4], 'server/line.ts', { 'server/line.ts': `import { install } from '../${W}'` }],
  [[2, 3], 'client/src/lens.ts', { 'client/src/lens.ts': "import x from './addon.node'" }],
  [[2], 'client/test/x.test.ts', { 'client/test/x.test.ts': "import x from './addon.wasm'" }],
  // What the walls read.
  [['read'], 'server/w.ts', { 'server/w.ts': { link: '../world/run.ts' } }],
  [['read'], 'server/.x', { 'server/.x/a.ts': "import '../../world/run.ts'" }],
  [['read'], 'world/.scen', { 'world/.scen/a.ts': 'export const a: number = 1' }],
  [['read'], 'server/node_modules', { 'server/node_modules/x/index.js': "export * from '../../../world/run.ts'", 'server/main.ts': "import './node_modules/x/index.js'" }],
  [['read'], 'server/test/h', { 'server/test/h': "import '../../world/run.ts'" }],
  [['read'], 'server/test/x.ts', { 'server/test/x.ts': "import { 'Worker' as W } from 'node:worker_threads'" }],
  [['read'], 'client/test/x.ts', { 'client/test/x.ts': "import { createRequire } from 'node:module'" }],
  [['read'], 'server/test/x.ts', { 'server/test/x.ts': "export const m = process.getBuiltinModule('node:module')" }],
  [['read', 7], 'client/src/other.ts', { 'client/src/other.ts': "import P from 'node:process'\nexport const d = P['dl' + 'open']" }],
  [['read'], 'client/src/lens.ts', { 'client/src/lens.ts': 'export const w = SharedWorker' }],
  [['read'], 'client/src/lens.ts', { 'client/src/lens.ts': "export const w = (self as any).importScripts" }],
  [['read'], 'client/test/x.test.ts', { 'client/test/x.test.ts': 'export const w = Worker' }],
  [['read'], 'client/test/x.test.ts', { 'client/test/x.test.ts': "export const g = globalThis['x']" }],
  [['read'], 'server/test/x.test.ts', { 'server/test/x.test.ts': "export const g = globalThis?.['x']" }],
  [['read'], 'client/test/x.test.ts', { 'tools/a.mjs': "export * from 'data'", 'client/test/x.test.ts': "import '../../tools/a.mjs'" }],
  [['read'], 'server/lib', { 'server/lib': { link: '../world' } }],
  [['read'], 'server/a.mts', { 'server/a.mts': 'export const a = 1' }],
  [['read'], 'server/a.cts', { 'server/a.cts': 'export const a = 1' }],
  [['read'], 'client/src/a.js', { 'client/src/a.js': 'export const a = 1' }],
  [['read'], 'client/src/a.mjs', { 'client/src/a.mjs': 'export const a = 1' }],
  [['read'], 'client/test/a.cjs', { 'client/test/a.cjs': 'exports.a = 1' }],
  [['read', 3], 'server/a.tsx', { 'server/a.tsx': 'export const a = 1' }],
  [['read', 3], 'client/src/a.jsx', { 'client/src/a.jsx': 'export const a = 1' }],
  [['read'], 'server/main.ts', { 'server/main.ts': "const p = '../world/run.ts'\nexport const r = import(p)" }],
  [['read'], 'server/main.ts', { 'server/main.ts': "export const r = import('../wor' + 'ld/run.ts')" }],
  [['read'], 'client/src/lens.ts', { 'client/src/lens.ts': 'export const r = import(`../../${"world"}/run.ts`)' }],
  [['read'], 'client/test/x.test.ts', { 'client/test/x.test.ts': 'export const r = (p: string) => require(p)' }],
  [['read'], 'server/main.ts', { 'server/main.ts': "import '../world%2frun.ts'" }],
  [['read'], 'server/main.ts', { 'server/main.ts': "import '../world/run.ts?x'" }],
  [['read'], 'server/main.ts', { 'server/main.ts': "import '../world/run.ts#x'" }],
  [['read'], 'server/main.ts', { 'server/main.ts': "import '..\\\\world\\\\run.ts'" }],
  [['read'], 'server/main.ts', { 'server/main.ts': "import '../w\\x6frld/run.ts'" }],
  [['read'], 'server/main.ts', { 'server/main.ts': `import { 'inst\\x61ll' as i } from '../${W}'` }],
  [['read'], 'server/main.ts', { 'server/main.ts': "import '/srv/world/run.ts'" }],
  [['read'], 'server/main.ts', { 'server/main.ts': "import 'file:///srv/world/run.ts'" }],
  [['read'], 'server/main.ts', { 'server/main.ts': "import { $ } from '#d'" }],
  [['read'], 'client/src/lens.ts', { 'client/src/lens.ts': "import 'left-pad'" }],
  [['read'], 'client/src/lens.ts', { 'client/src/lens.ts': "import './.\t./.\t./server/line.ts'" }],
  [['read'], 'client/test/x.test.ts', { 'client/test/x.test.ts': "import './ ../../../server/line.ts'" }],
  [['read'], 'client/test/x.test.ts', { 'client/test/x.test.ts': "import '../../crates/wasm/pkg/sim.js'" }],
  [['read', 7], 'client/src/lens.ts', { 'client/src/lens.ts': "export const f = (globalThis as any)['fetch']" }],
  [['read'], 'client/src/a.d.ts', { 'client/src/a.d.ts': 'export declare const a: number' }],
  [['read'], 'client/src/a.json', { 'client/src/a.json': '{}' }],
  [['read'], 'client/src/lens.ts', { 'client/src/lens.ts': "export const l = (m: any) => m._linkedBinding('x')" }],
  [['read'], 'client/src/lens.ts', { 'client/src/lens.ts': "export const l = (m: any) => m['createRequire']('/')" }],
  [['read'], 'client/test/x.test.ts', { 'client/test/x.test.ts': "export const l = async () => (await import('node:module') as any)['createRequire'](import.meta.url)('../../server/line.ts')" }],
  [['read'], 'client/src/lens.ts', { 'client/src/lens.ts': "export const l = (m: any) => m.require('../../server/line.ts')" }],
  [['read'], 'client/test/x.test.ts', { 'client/test/x.test.ts': "import { Module } from 'node:module'\nexport const l = new Module('x').require('../../server/line.ts')" }],
  [['read'], 'client/test/x.test.ts', { 'client/test/x.test.ts': "export const l = require?.('../../server/line.ts')" }],
  [['read'], 'client/src/test/x.ts', { 'tools/x.mjs': 'export const x = 1', 'client/src/test/x.ts': "import { x } from '../../../tools/x.mjs'" }],
  [['read'], 'client/src/lens.ts', { 'client/src/lens.ts': "export const w = new Worker(new URL('../../world/run.ts', import.meta.url))" }],
  [['read'], 'server/test/x.test.ts', { 'server/test/x.test.ts': "export const g = globalThis['x']" }],
  [['read'], 'client/test/x.test.ts', { 'debug/a.ts': "export * from '../server/main.ts'", 'client/test/x.test.ts': "import '../../debug/a.ts'" }],
  [[1], 'server/test/x.test.ts', { 'debug/a.ts': "export * from './b.ts'", 'debug/b.ts': "export * from '../world/run.ts'", 'server/test/x.test.ts': "import '../../debug/a.ts'" }],
  [['read'], 'server/main.ts', { 'debug/a.ts': 'export const a = 1', 'server/main.ts': "import { a } from '../debug/a.ts'" }],
  [['read'], 'client/test/x.test.ts', { 'tools/a.mjs': 'export const f = (p) => import(p)', 'client/test/x.test.ts': "import '../../tools/a.mjs'" }],
  // Wall 5, an example's imports and files.
  [[5], 'examples/01/a.ts', { 'examples/01/a.ts': "import { r } from '../../world/run.ts'" }],
  [[5], 'examples/01/a.ts', { 'examples/01/a.ts': "import { open } from '../../client/src/index.ts'" }],
  [[5], 'examples/01/a.ts', { 'examples/01/a.ts': "import { fero } from '../../server/open.ts'" }],
  [[5], 'examples/01/a.ts', { 'examples/01/a.ts': "import { $ } from 'data'" }],
  [[5], 'examples/01/a.ts', { 'examples/01/a.ts': "import fs from 'fs'" }],
  [[5], 'examples/01/a.ts', { 'examples/01/a.ts': "import { b } from '../02/b.ts'" }],
  [[5], 'examples/01/a.ts', { 'examples/01/a.ts': "export const f = (p: string) => import(p)" }],
  [[5], 'examples/01/a.ts', { 'examples/01/a.ts': "export const r = process.getBuiltinModule('node:fs')" }],
  [[5], 'examples/01/a.js', { 'examples/01/a.js': 'export const a = 1' }],
  [[5], 'examples/01/lib', { 'examples/01/lib': { link: '../../world' } }],
  [[5], 'examples/a.ts', { 'examples/a.ts': "import { b } from './b.ts'" }],
  [[5], 'examples/01/a.ts', { 'examples/01/a.ts': "import { b } from '../lib.ts'", 'examples/lib.ts': 'export const b = 1' }],
  [[5], 'examples/01/check.ts', { 'examples/01/check.ts': "import { b } from '../all.ts'", 'examples/all.ts': 'export const b = 1' }],
  // Wall 6, the browser's cone from client/src/web.ts.
  [[6, 7], 'client/src/lens.ts', { 'client/src/lens.ts': "import path from 'node:path'\nexport const n = path.join" }],
  [[6, 7], 'client/src/lens.ts', { 'client/src/lens.ts': "import { readFileSync } from 'fs'\nexport const n = readFileSync" }],
  [[6, 7], 'client/src/lens.ts', { 'client/src/lens.ts': "export const n = import('node:path')" }],
  [[6, 7], 'client/src/lens.ts', { 'client/src/lens.ts': "export { join } from 'node:path'" }],
  [[6, 7], 'client/src/deep/b.ts', { 'client/src/lens.ts': "import { a } from './deep/a.ts'\nexport const n = a", 'client/src/deep/a.ts': "import { b } from './b.ts'\nexport const a = b", 'client/src/deep/b.ts': "import os from 'node:os'\nexport const b = os.platform" }],
  [[6, 7], 'client/src/lens.ts', { 'client/src/lens.ts': "import { type X } from 'node:path'\nexport type { X }" }],
  [[6], 'client/src/lens.ts', { 'client/src/lens.ts': "export const n = await Promise.resolve(1)" }],
  [[6], 'client/src/lens.ts', { 'client/src/lens.ts': "const onNode = true\nexport const n = onNode ? await import('./deep.ts') : null", 'client/src/deep.ts': 'export const d = 1' }],
  [[6], 'client/src/lens.ts', { 'client/src/lens.ts': "await Promise.resolve(1)" }],
  [[6], 'client/src/lens.ts', { 'client/src/lens.ts': "for await (const x of []) void x" }],
  [[6], 'client/src/lens.ts', { 'client/src/lens.ts': "if (now() > 0) {\n}\nexport const n = (\n  await Promise.resolve(1)\n)" }],
  [[6], 'client/src/lens.ts', { 'client/src/lens.ts': "export const n = `${1}` + await Promise.resolve('x')" }],
  [[6], 'client/src/deep/x.ts', { 'client/src/lens.ts': "export * from './deep/x.ts'", 'client/src/deep/x.ts': "import { t } from '../lens.ts'\nexport const x = [t, await 1]" }],
  // Wall 7, client/src's own: what it imports, and what it names, after a dot and in a template too.
  [[7], 'client/src/lens.ts', { 'client/src/lens.ts': "import { lane } from 'data'" }],
  [[7], 'client/src/lens.ts', { 'client/src/lens.ts': "import type { Lane } from '../../../data/api/index.ts'" }],
  [[7], 'client/src/data.ts', { 'client/src/data.ts': "import { $ } from '../../../data/api/index.ts'" }],
  [[7], 'client/src/lens.ts', { 'client/lib/a.ts': 'export const a = 1', 'client/src/lens.ts': "import { a } from '../lib/a.ts'" }],
  [[7], 'client/src/lens.ts', { 'client/src/lens.ts': "export const s = (m: any) => Reflect.get(m, 'WebSocket')" }],
  [[7], 'client/src/lens.ts', { 'client/src/lens.ts': "declare const top: unknown\nexport const f = (top as any)['fetch']" }],
  [[3, 7], 'client/src/other.ts', { 'client/src/other.ts': "import { connect } from 'net'" }],
  [[3, 7], 'client/src/other.ts', { 'client/src/other.ts': 'export const t = `${(await import("node:net")).connect}`' }],
  [[7], 'client/src/world.ts', { 'client/src/world.ts': "import type { Socket } from 'node:net'" }],
  [[7], 'client/src/node.ts', { 'client/src/node.ts': "import fs from 'node:fs'" }],
  [[3, 7], 'client/src/rule-env.ts', { 'client/src/rule-env.ts': "import net from 'node:net'" }],
  [[7], 'client/src/lens.ts', { 'client/src/lens.ts': 'export const s = (url: string) => new WebSocket(url)' }],
  [[7], 'client/src/lens.ts', { 'client/src/lens.ts': 'export const s = (url: string) => `${new WebSocket(url)}`' }],
  [[7], 'client/src/lens.ts', { 'client/src/lens.ts': 'export const f = fetch' }],
  [[7], 'client/src/web.ts', { 'client/src/web.ts': 'export const f = fetch' }],
  [[7], 'client/src/world.ts', { 'client/src/world.ts': 'export const s = (url: string) => new WebSocket(url)' }],
  [[6, 7], 'client/src/web.ts', { 'client/src/web.ts': "import path from 'node:path'\nexport const n = path.join" }],
  [[7], 'client/src/lens.ts', { 'client/src/lens.ts': 'export const f = (url: string) => fetch?.(url)' }],
  [[7], 'client/src/lens.ts', { 'client/src/lens.ts': 'export const f = (url: string) => globalThis?.fetch(url)' }],
  [[7], 'client/src/lens.ts', { 'client/src/lens.ts': 'export const f = (url: string) => self.fetch(url)' }],
  [[3, 7], 'client/src/lens.ts', { 'client/src/lens.ts': 'export const r = (x: object) => new WeakRef(x)' }],
  [[3, 7], 'client/src/lens.ts', { 'client/src/lens.ts': 'export const r = (x: object) => `${new WeakRef(x)}`' }],
  [[3, 7], 'client/src/lens.ts', { 'client/src/lens.ts': 'export const r = new FinalizationRegistry(() => {})' }],
  [[3, 7], 'client/src/sub/world.ts', { 'client/src/sub/world.ts': 'export const r = new FinalizationRegistry(() => {})' }],
  [[7], 'client/src/world.ts', { 'client/src/world.ts': 'export const r = (x: object) => new WeakRef(x)' }],
]
const LET_IN = [
  ['a test in a deeper test folder', { 'server/derive/test/x.test.ts': CLEAN['server/test/line.test.ts'].replaceAll("'../", "'../../") }],
  ['a whole import of world.ts in a test', { 'server/test/x.test.ts': `import * as w from '../../${W}'` }],
  ['the names of wall 7 in a comment, inside a string and in a test', { 'client/src/lens.ts': "// WeakRef, fetch\nexport const s = 'a WebSocket'", 'client/test/x.test.ts': "import net from 'node:net'\nexport const t = [fetch, net.connect]" }],
  ['the registry of the collector in world.ts', { 'client/src/world.ts': `${CLEAN[W]}\nexport const r = new FinalizationRegistry(() => {})` }],
  ['the client importing data', { 'client/src/data.ts': "import { $ } from 'data'" }],
  ['the backing re-exporting data', { 'server/backing.ts': "export * from 'data'" }],
  ['a client file that imports data without re-exporting it', { 'client/src/data.ts': "import { $ } from 'data'\nexport const d = $", 'server/main.ts': "import { d } from '../client/src/data.ts'" }],
  ['the line asking for native code', { 'server/line.ts': "import { createRequire } from 'node:module'" }],
  ['a type of the line', { 'server/main.ts': "import type { Line } from './line.ts'" }],
  ['a plain name from world.ts', { 'server/main.ts': `import { now } from '../${W}'` }],
  ['process by a name', { 'server/main.ts': 'export const e = process.env.X ?? process?.argv' }],
  ['a built-in by its bare name', { 'server/main.ts': "import fs from 'fs'\nexport const f = fs.readFileSync" }],
  ['the debugger in a test', { 'debug/a.ts': "export * from './b.ts'\nexport * from '../server/main.ts'", 'debug/b.ts': "export * from '../client/src/lens.ts'", 'server/test/x.test.ts': "import '../../debug/a.ts'", 'client/test/x.test.ts': "import '../../debug/b.ts'" }],
  ['a tool in a test', { 'tools/scan.mjs': "import fs from 'node:fs'\nexport * from './more.mjs'\nexport const s = fs", 'tools/more.mjs': 'export const m = 1', 'client/test/x.test.ts': "import { s } from '../../tools/scan.mjs'" }],
  ['a client name that is not data\'s', { 'client/src/data.ts': "export { $ } from 'data'\nexport const fold = 1", 'client/src/index.ts': "export { fold } from './data.ts'", 'server/open.ts': "import { fold } from '../client/src/index.ts'" }],
  ['the open calling the binding check', { 'server/open.ts': `import { binds } from '../${W}'\nexport const b = binds('x')` }],
  ['an import attribute', { 'server/main.ts': "export const j = import('./x.json', { with: { type: 'json' } })", 'server/x.json': '{}' }],
  ['the world reaching anything', { 'world/x.ts': "import { r } from './run.ts'\nexport const n = import(String(r))" }],
  ['Node\'s half outside the browser\'s cone', { 'client/src/node.ts': "import net from 'node:net'\nexport const n = await Promise.resolve(net.connect)", 'client/src/live.ts': "import { n } from './node.ts'\nexport const l = n" }],
  ['a type of Node\'s half, an async function and an async arrow in the browser\'s cone', { 'client/src/node.ts': "import net from 'node:net'\nexport type Half = typeof net.connect", 'client/src/lens.ts': "import type { Half } from './node.ts'\nexport const s: Half | null = null\nexport async function f() { await 1 }\nexport const g = async () => await 2\nexport const h = { await: 1, s: 'await 3' }\nexport const i = `await ${1}`\n// await 4" }],
  ['an example\'s own imports, and its servers\' dirs', { 'examples/01/a.ts': "import fs from 'node:fs'\nimport { fero } from '../../server/index.ts'\nimport { b } from './b.ts'\nexport const a = [fs, fero, b, process.argv]", 'examples/01/b.ts': 'export const b = 1', 'examples/01/check.ts': "import { c } from '../lib.ts'\nexport const d = c", 'examples/lib.ts': "import { fero } from '../server/index.ts'\nexport const c = fero", 'examples/01/README.md': '# 01', 'examples/package.json': '{}', 'examples/01/data/1/journal.bin': 'x', 'examples/01/.fero/1/log': 'x' }],
]

function plantTree(dir, extra) {
  const put = (f, text) => {
    const at = path.join(dir, f)
    fs.mkdirSync(path.dirname(at), { recursive: true })
    if (typeof text === 'object') return fs.symlinkSync(text.link, at)
    const before = fs.existsSync(at) ? fs.readFileSync(at, 'utf8') : ''
    fs.writeFileSync(at, `${before}${text.replaceAll('@ROOT@', path.basename(dir))}\n`)
  }
  for (const [f, text] of Object.entries(CLEAN)) put(f, text)
  for (const [f, text] of Object.entries(extra)) put(f, text)
}

function selftest() {
  const missed = []
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'walls-'))
  try {
    const clean = path.join(tmp, 'clean')
    plantTree(clean, {})
    const got = walls(clean).problems
    if (got.length) missed.push(`the clean tree breaks a wall: ${got.join('; ')}`)
    const label = w => (typeof w === 'number' ? `wall ${w}` : w)
    PLANTS.forEach(([ws, file, extra], i) => {
      const dir = path.join(tmp, `p${i}`)
      plantTree(dir, extra)
      const got = walls(dir).problems
      const mine = got.filter(p => ws.some(w => p.startsWith(`${label(w)}: ${file}:`)))
      const each = ws.every(w => got.some(p => p.startsWith(`${label(w)}: ${file}:`)))
      if (!each || mine.length !== got.length) missed.push(`${ws.map(label).join(' and ')} in ${file} (${JSON.stringify(extra)}): the check gave ${got.length ? got.join('; ') : 'nothing'}`)
    })
    LET_IN.forEach(([what, extra], i) => {
      const dir = path.join(tmp, `l${i}`)
      plantTree(dir, extra)
      const got = walls(dir).problems
      if (got.length) missed.push(`${what} is allowed, but the check gave ${got.join('; ')}`)
    })
    const cli = dir => spawnSync(process.execPath, [fileURLToPath(import.meta.url), '--root', dir], { encoding: 'utf8' })
    const red = cli(path.join(tmp, 'p0')), green = cli(clean)
    if (red.status !== 1 || !/^FAILED walls: 1 problem$/m.test(red.stdout)) missed.push(`the command on a plant ended ${red.status}`)
    if (green.status !== 0 || !/^ok walls: /m.test(green.stdout)) missed.push(`the command on the clean tree ended ${green.status}`)
  } finally { fs.rmSync(tmp, { recursive: true, force: true }) }
  if (missed.length) {
    console.log(`FAILED walls --selftest: ${missed.length} case${missed.length === 1 ? '' : 's'} went wrong`)
    for (const m of missed) console.log('  - ' + m)
    return 1
  }
  console.log(`ok walls --selftest: ${PLANTS.length} plants, each breaks its wall alone; ${LET_IN.length} allowed forms and the clean tree pass`)
  return 0
}

function main() {
  const args = process.argv.slice(2)
  if (args.includes('--selftest')) process.exit(selftest())
  const at = args.indexOf('--root')
  const root = at >= 0 ? path.resolve(args[at + 1] ?? '') : repo
  if (!fs.existsSync(root)) { console.log(`FAILED walls: no such folder: ${root}`); process.exit(1) }
  process.exit(report(root, at >= 0 ? root : 'the repo'))
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main()
