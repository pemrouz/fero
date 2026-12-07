#!/usr/bin/env node
// The walls (server/DESIGN.md 1, gate 14): what server/, client/ and world/ may reach.
//
//   node tools/walls.mjs                 check the repo; ends "ok walls: ..."
//   node tools/walls.mjs --root <dir>    check a copy laid out like the repo
//   node tools/walls.mjs --selftest      plant each break in a small tree; every plant must
//                                        break its wall and no other, every allowed form
//                                        must pass, and the clean tree must pass
//
// The four walls, as the server page draws them:
//   1. server/ and client/ never import world/, the test world; client/ never imports server/,
//      since a browser loads client/ alone.
//   2. Only server/line.ts names the line: in server/, but its test/ folders, no other file puts
//      one in place (installLine, uninstallLine, by name or by taking line.ts whole) or loads
//      native code (a .node or .wasm file, a path into crates/, dlopen, createRequire,
//      getBuiltinModule, or `process` used as anything but `process.<name>`), so the line has
//      one way in. Only server/backing.ts imports `data`: the package, a path that leaves the
//      repo, or a client file that re-exports one.
//   3. Only client/src/world.ts reads a clock, a random source or a timer: the recorder page's
//      clock lint (tools/clock-lint.mjs), run here as it is.
//   4. Only three places ask whether a world is on: client/src/world.ts, which says; server/
//      line.ts, the line's install; server/open.ts, the open's binding check. No other file
//      names `worldOn`. No file takes world.ts whole (`import * as`, `import()`, `export *`,
//      as types too) or takes its `install` or `uninstall`, which put a world in place: the
//      three that ask included. world/ and every test/ folder are the world's own and are left
//      out of this wall.
//
// What it reads ("read" below): every file of server/ and client/, hidden folders too. Code
// there is .ts, and no file is a link. Each import names one plain string: a relative path
// with no `\`, `%`, `?` or `#`, a Node built-in, or `data`. No `import()` or `require()` takes
// a path made at run time, and no file names `Worker` or reaches a global by `[...]`, which
// load code by a path it cannot read. A file outside the three folders that one of theirs
// imports is followed, and its imports count as the importer's. Code is read through
// rule-scan's `mask`, so a name in a comment or a string is no name.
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
const WORLD_FILE = 'client/src/world.ts'
const LINE_FILE = 'server/line.ts'
const BACKING = 'server/backing.ts'
const ASKS = new Set([WORLD_FILE, LINE_FILE, 'server/open.ts'])
const TEST = /^(?:server|client)\/(?:.*\/)?test\//
const BUILTIN = new Set(builtinModules)
// Names in server/ that reach the line's install or native code, but in line.ts.
const LINE_NAMES = ['installLine', 'uninstallLine', 'dlopen', 'createRequire', 'getBuiltinModule', 'Reflect']
// Names in server/ and client/ that load code by a path the walls cannot read.
const LOADERS = ['Worker', 'SharedWorker', 'importScripts']
const GLOBALS = ['globalThis', 'global', 'self', 'window', 'process', 'module', 'require']

const under = (p, dir) => p !== null && (p === dir || p.startsWith(`${dir}/`))
const lineOf = (text, at) => text.slice(0, at).split('\n').length

// Every file under server/ and client/, as { files, links, other }: code files, links, and
// code files that are not .ts; each a path from `root` with `/`.
export function sources(root) {
  const files = [], links = [], other = []
  const walk = rel => {
    for (const name of fs.readdirSync(path.join(root, rel))) {
      if (name === 'node_modules') continue
      const r = `${rel}/${name}`
      const st = fs.lstatSync(path.join(root, r))
      if (st.isSymbolicLink()) links.push(r)
      else if (st.isDirectory()) walk(r)
      else if (st.isFile() && CODE.test(name)) (name.endsWith('.ts') && !/\.[cm]ts$/.test(name) ? files : other).push(r)
    }
  }
  for (const r of CHECKED) if (fs.existsSync(path.join(root, r))) walk(r)
  return { files: files.sort(), links: links.sort(), other: other.sort() }
}

// The end of the string that starts at `k` (its opening quote), or -1 when it is no plain
// literal (a template with `${`).
const stringEnd = (src, strings, k) => {
  let end = k + 1
  while (end < src.length && src[end] !== src[k]) {
    if (src[end] === '\\') end++
    else if (src[k] === '`' && src[end] === '$' && src[end + 1] === '{') return -1
    end++
  }
  return end < src.length ? end : -1
}

// A file's code, which places are strings, what it imports, and where it loads a path made at
// run time: { code, strings, imports: [{ spec, line, how, names, reexport }], runtime: [line] }.
// `how` is 'static', 'whole' (import * as, export *) or 'dynamic' (import(), require()).
export function read(src) {
  const strings = new Uint8Array(src.length)
  const code = mask(src, false, strings)
  const imports = []
  for (let k = 0; k < src.length; k++) {
    if (!strings[k] || (k > 0 && strings[k - 1]) || !`'"\``.includes(src[k])) continue
    const from = Math.max(0, k - 600)
    const before = code.slice(from, k)
    let how = ''
    if (/(?<![\w$.])(?:import|require)\s*\(\s*$/.test(before)) how = 'dynamic'
    else if (/(?<![\w$.])import\s+(?:type\s+)?(?:[\w$]+\s*,\s*)?\*\s*as\s+[\w$]+\s+from\s*$/.test(before)) how = 'whole'
    else if (/(?<![\w$.])export\s+(?:type\s+)?\*\s*(?:as\s+[\w$]+\s+)?from\s*$/.test(before)) how = 'whole'
    else if (/(?<![\w$.])(?:from|import)\s*$/.test(before)) how = 'static'
    if (!how) continue
    const end = stringEnd(src, strings, k)
    const spec = end < 0 ? null : src.slice(k + 1, end)
    const reexport = /(?<![\w$.])export\s+(?:type\s+)?(?:\*\s*(?:as\s+[\w$]+\s+)?|\{[^{}]*\}\s*)from\s*$/.test(before)
    const braces = /\{([^{}]*)\}\s*from\s*$/d.exec(before)
    const raw = braces ? src.slice(from + braces.indices[1][0], from + braces.indices[1][1]) : ''
    const names = raw.split(',').map(n => n.trim().replace(/^type\s+/, '').split(/\s+as\s+/)[0].trim().replace(/^(['"])(.*)\1$/s, '$2')).filter(Boolean)
    imports.push({ spec, line: lineOf(code, k), how, names, reexport })
  }
  // An import() or require() whose argument is not one plain string.
  const runtime = []
  for (const m of code.matchAll(/(?<![\w$.])(?:import|require)\s*\(/g)) {
    if (strings[m.index]) continue
    let j = m.index + m[0].length
    while (/\s/.test(src[j] ?? '')) j++
    const end = `'"\``.includes(src[j] ?? '') && strings[j] ? stringEnd(src, strings, j) : -1
    let after = end + 1
    while (end >= 0 && /\s/.test(code[after] ?? '')) after++
    if (end < 0 || !/[),]/.test(code[after] ?? '')) runtime.push(lineOf(code, m.index))
  }
  return { code, strings, imports, runtime }
}

// Each place `word` stands as a name in code, not in a string.
const names = (code, strings, word) => [...code.matchAll(new RegExp(`(?<![\\w$])${word}(?![\\w$])`, 'g'))].filter(m => !strings[m.index])

// What a specifier is: { kind: 'path' | 'builtin' | 'data' | 'bad', to, why }. A path's `to`
// is where it lands from `root`, through links, or null when it leaves the repo.
function resolve(root, file, spec) {
  if (spec === null) return { kind: 'bad', why: 'a path made at run time' }
  if (spec.includes('\\')) return { kind: 'bad', why: `${spec}, with an escape or a \`\\\`` }
  if (spec === '.' || spec === '..' || spec.startsWith('./') || spec.startsWith('../')) {
    if (/[%?#]/.test(spec)) return { kind: 'bad', why: `${spec}, with a \`%\`, \`?\` or \`#\`` }
    const at = path.posix.normalize(path.posix.join(path.posix.dirname(file), spec))
    if (at.startsWith('../')) return { kind: 'path', to: null }
    let real = path.join(root, at)
    try { real = fs.realpathSync(real) } catch { return { kind: 'path', to: at } }
    const rel = path.relative(fs.realpathSync(root), real).split(path.sep).join('/')
    return { kind: 'path', to: rel.startsWith('../') || path.isAbsolute(rel) ? null : rel }
  }
  if (spec.startsWith('node:') || BUILTIN.has(spec)) return { kind: 'builtin' }
  if (spec === 'data' || spec.startsWith('data/')) return { kind: 'data' }
  return { kind: 'bad', why: `${spec}, which is no relative path, Node built-in or \`data\`` }
}

// The walls over `root`: { files, problems }, each problem "wall N: file:line: what" or
// "read: file:line: what".
export function walls(root) {
  const { files, links, other } = sources(root)
  const problems = []
  const say = (wall, file, line, what) => problems.push(`${typeof wall === 'number' ? `wall ${wall}` : wall}: ${file}:${line}: ${what}`)
  for (const l of links) say('read', l, 1, 'a link: the walls follow no link')
  for (const o of other) say('read', o, 1, 'code that is not .ts: server/ and client/ hold TypeScript as .ts')
  const cache = new Map()
  const parsed = f => {
    if (!cache.has(f)) {
      let src = null
      try { src = fs.readFileSync(path.join(root, f), 'utf8') } catch { src = null }
      cache.set(f, src === null ? null : read(src))
    }
    return cache.get(f)
  }
  // A client file's re-exports, followed: whether they reach `data` or leave the repo.
  const reexportsData = (f, seen = new Set()) => {
    if (seen.has(f)) return false
    seen.add(f)
    for (const i of parsed(f)?.imports ?? []) {
      if (!i.reexport) continue
      const r = resolve(root, f, i.spec)
      if (r.kind === 'data' || (r.kind === 'path' && r.to === null)) return true
      if (r.kind === 'path' && r.to !== null && CODE.test(r.to) && reexportsData(r.to, seen)) return true
    }
    return false
  }
  for (const f of files) {
    const me = parsed(f)
    const test = TEST.test(f)
    const inServer = under(f, 'server'), inClient = under(f, 'client')
    const product = inServer && !test
    const { code, strings } = me
    for (const line of me.runtime) say('read', f, line, 'loads a path made at run time: an import() or require() takes one plain string')
    // The file's imports, and those of each file outside the three folders it reaches.
    const all = me.imports.map(i => ({ ...i, via: null, from: f }))
    const seen = new Set([f])
    for (let k = 0; k < all.length; k++) {
      const i = all[k]
      const r = resolve(root, i.from, i.spec)
      i.r = r
      if (r.kind !== 'path' || r.to === null || seen.has(r.to)) continue
      seen.add(r.to)
      if (under(r.to, 'server') || under(r.to, 'client') || under(r.to, 'world') || !CODE.test(r.to)) continue
      const hop = parsed(r.to)
      if (hop === null) continue
      const via = i.via ?? r.to
      if (hop.runtime.length) say('read', f, i.line, `reaches ${r.to}, which loads a path made at run time`)
      for (const j of hop.imports) all.push({ ...j, line: i.line, via, from: r.to })
    }
    for (const i of all) {
      const { spec, line, how, names: took, r, via } = i
      const through = via ? `, through ${via}` : ''
      const verb = via ? 'reaches' : 'imports'
      if (r.kind === 'bad') { say('read', f, line, `${verb} ${r.why}${through}: the walls cannot follow it`); continue }
      for (const n of took) if (n.includes('\\')) say('read', f, line, `takes a name with an escape, ${n}`)
      const to = r.kind === 'path' ? r.to : null
      // Wall 1.
      if (under(to, 'world')) say(1, f, line, `${verb} ${spec}, in world/${through}`)
      if (inClient && under(to, 'server')) say(1, f, line, `${verb} ${spec}, in server/${through}`)
      // Wall 2.
      if (product && f !== LINE_FILE) {
        if (/\.(?:node|wasm)$/.test(spec) || under(to, 'crates')) say(2, f, line, `loads native code, ${spec}, outside ${LINE_FILE}${through}`)
        if (to === LINE_FILE && how !== 'static') say(2, f, line, `takes ${LINE_FILE} whole${through}, which reaches its install`)
        for (const n of took) if (n === 'installLine' || n === 'uninstallLine') say(2, f, line, `takes \`${n}\`${through}, outside ${LINE_FILE}`)
      }
      if (product && f !== BACKING) {
        if (r.kind === 'data' || (r.kind === 'path' && to === null)) say(2, f, line, `${verb} ${spec}, \`data\`, outside ${BACKING}${through}`)
        else if (under(to, 'client') && CODE.test(to) && reexportsData(to)) say(2, f, line, `${verb} ${spec}, which re-exports \`data\`, outside ${BACKING}${through}`)
      }
      // Wall 4.
      if (to === WORLD_FILE && !test && f !== WORLD_FILE) {
        if (how !== 'static') say(4, f, line, `takes ${WORLD_FILE} whole${through}`)
        for (const n of took) {
          if (n === 'install' || n === 'uninstall') say(4, f, line, `takes \`${n}\` from ${WORLD_FILE}${through}, which only world/ and tests may`)
          if (n === 'worldOn' && !ASKS.has(f)) say(4, f, line, `takes \`worldOn\`${through}, asking whether a world is on`)
        }
      }
    }
    for (const w of LOADERS) for (const m of names(code, strings, w)) say('read', f, lineOf(code, m.index), `names \`${w}\`, which loads code by a path the walls cannot read`)
    for (const g of GLOBALS) {
      for (const m of code.matchAll(new RegExp(`(?<![\\w$])${g}\\s*(?:\\?\\.\\s*)?\\[`, 'g'))) {
        if (!strings[m.index]) say('read', f, lineOf(code, m.index), `reaches \`${g}\` by \`[...]\`, a name the walls cannot read`)
      }
    }
    if (product && f !== LINE_FILE) {
      for (const w of LINE_NAMES) {
        for (const m of names(code, strings, w)) say(2, f, lineOf(code, m.index), `names \`${w}\` outside ${LINE_FILE}`)
      }
      // `process` only as `process.<name>`: passed whole, it reaches dlopen by any name.
      for (const m of names(code, strings, 'process')) {
        const after = code.slice(m.index + 'process'.length)
        if (!/^\s*(?:\?\.|\.)\s*[A-Za-z_$]/.test(after) && !/^\s*\[/.test(after)) say(2, f, lineOf(code, m.index), `uses \`process\` as a value, which reaches native code by any name`)
      }
    }
    if (!ASKS.has(f) && !test) for (const m of names(code, strings, 'worldOn')) say(4, f, lineOf(code, m.index), `names \`worldOn\`, asking whether a world is on`)
  }
  // Wall 3: the clock lint, as it is.
  for (const p of clockLint(root).problems) problems.push(`wall 3: ${p}`)
  return { files, problems }
}

function report(root, label) {
  const { files, problems } = walls(root)
  console.log(`walls: ${label}: ${files.length} .ts file${files.length === 1 ? '' : 's'} under ${CHECKED.join('/ and ')}/`)
  if (problems.length) {
    console.log(`\nFAILED walls: ${problems.length} problem${problems.length === 1 ? '' : 's'}`)
    for (const p of problems.slice(0, 60)) console.log('  - ' + p)
    return 1
  }
  console.log(`\nok walls: ${files.length} file${files.length === 1 ? '' : 's'}, walls 1 to 4 hold`)
  return 0
}

// --selftest: a small clean tree, then one plant at a time. A plant is [walls, the file the
// problems name, { file: text to add, or { link } }]: it must break those walls, each at least
// once, and nothing else. An allowed form is [what, { file: text }]: the tree must stay clean.
const CLEAN = {
  'client/src/world.ts': 'export const worldOn = (): boolean => false\nexport const install = (): void => {}\nexport const uninstall = (): void => {}\nexport const now = (): number => 0\n',
  'client/src/lens.ts': "import { now } from './world.ts'\nexport const t = now()\n",
  'server/line.ts': "import { worldOn } from '../client/src/world.ts'\nexport const installLine = (): void => { if (!worldOn()) throw new Error('no') }\nexport const uninstallLine = (): void => {}\nexport const line = (): number => 0\n",
  'server/open.ts': "import { worldOn, now } from '../client/src/world.ts'\nexport const bound = (): boolean => worldOn() && now() >= 0\n",
  'server/backing.ts': "import { $ } from 'data'\nexport const b = $\n",
  'server/main.ts': "import { line } from './line.ts'\n// installLine, worldOn and Date.now() in a comment are no names\nexport const s = ['worldOn installLine', `${'installLine'}`, line()]\n",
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
  [[1], 'server/.x/a.ts', { 'server/.x/a.ts': "import '../../world/run.ts'" }],
  [[1], 'client/src/lens.ts', { 'tools/a.mjs': "export * from '../world/run.ts'", 'client/src/lens.ts': "import '../../tools/a.mjs'" }],
  [[1], 'server/main.ts', { 'tools/a.mjs': "export * from './b.mjs'", 'tools/b.mjs': "export * from '../world/run.ts'", 'server/main.ts': "import '../tools/a.mjs'" }],
  // Wall 2.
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
  [[2], 'server/main.ts', { 'server/main.ts': "export const g = Reflect.ownKeys(Object)" }],
  [[2], 'server/main.ts', { 'server/main.ts': "import { $ } from 'data'" }],
  [[2], 'server/bad.ts', { 'server/bad.ts': "import { $ } from 'data'" }],
  [[2], 'server/items.ts', { 'server/items.ts': "export { mount } from 'data/seam'" }],
  [[2], 'server/run.ts', { 'server/run.ts': "import * as data from '../../data/api/index.ts'" }],
  [[2], 'server/main.ts', { 'client/src/data.ts': "export { $ } from 'data'", 'server/main.ts': "import { $ } from '../client/src/data.ts'" }],
  [[2], 'server/main.ts', { 'client/src/data.ts': "export * from './more.ts'", 'client/src/more.ts': "export * from 'data'", 'server/main.ts': "import { $ } from '../client/src/data.ts'" }],
  [[2], 'server/main.ts', { 'client/src/data.ts': "export * from '../../../data/api/index.ts'", 'server/main.ts': "import { $ } from '../client/src/data.ts'" }],
  [[2], 'server/main.ts', { 'tools/a.mjs': "export * from 'data'", 'server/main.ts': "import '../tools/a.mjs'" }],
  // Wall 3.
  [[3], 'server/main.ts', { 'server/main.ts': 'export const t = Date.now()' }],
  [[3], 'client/src/lens.ts', { 'client/src/lens.ts': 'export const r = Math.random()' }],
  // Wall 4.
  [[4], 'server/main.ts', { 'server/main.ts': `import { worldOn } from '../${W}'` }],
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
  // What the walls read.
  [['read'], 'server/w.ts', { 'server/w.ts': { link: '../world/run.ts' } }],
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
  [['read'], 'server/main.ts', { 'server/main.ts': "export const d = process['dl' + 'open']" }],
  [['read'], 'server/main.ts', { 'server/main.ts': `import { 'inst\\x61ll' as i } from '../${W}'` }],
  [['read'], 'server/main.ts', { 'server/main.ts': "import '/srv/world/run.ts'" }],
  [['read'], 'server/main.ts', { 'server/main.ts': "import 'file:///srv/world/run.ts'" }],
  [['read'], 'server/main.ts', { 'server/main.ts': "import { $ } from '#d'" }],
  [['read'], 'client/src/lens.ts', { 'client/src/lens.ts': "import 'left-pad'" }],
  [['read'], 'client/src/lens.ts', { 'client/src/lens.ts': "export const w = new Worker(new URL('../../world/run.ts', import.meta.url))" }],
  [['read'], 'server/test/x.test.ts', { 'server/test/x.test.ts': "export const g = globalThis['x']" }],
  [['read'], 'server/main.ts', { 'tools/a.mjs': 'export const f = (p) => import(p)', 'server/main.ts': "import '../tools/a.mjs'" }],
]
const LET_IN = [
  ['a test in a deeper test folder', { 'server/derive/test/x.test.ts': CLEAN['server/test/line.test.ts'].replaceAll("'../", "'../../") }],
  ['a whole import of world.ts in a test', { 'server/test/x.test.ts': `import * as w from '../../${W}'` }],
  ['the client importing data', { 'client/src/lens.ts': "import { $ } from 'data'" }],
  ['the backing re-exporting data', { 'server/backing.ts': "export * from 'data'" }],
  ['a client file that imports data without re-exporting it', { 'client/src/data.ts': "import { $ } from 'data'\nexport const d = $", 'server/main.ts': "import { d } from '../client/src/data.ts'" }],
  ['the line asking for native code', { 'server/line.ts': "import { createRequire } from 'node:module'" }],
  ['a type of the line', { 'server/main.ts': "import type { Line } from './line.ts'" }],
  ['a plain name from world.ts', { 'server/main.ts': `import { now } from '../${W}'` }],
  ['process by a name', { 'server/main.ts': 'export const e = process.env.X ?? process?.argv' }],
  ['a built-in by its bare name', { 'server/main.ts': "import fs from 'fs'\nexport const f = fs" }],
  ['a file outside the folders', { 'tools/b.mjs': 'export const b = 1', 'server/main.ts': "import { b } from '../tools/b.mjs'" }],
  ['an import attribute', { 'server/main.ts': "export const j = import('./x.json', { with: { type: 'json' } })", 'server/x.json': '{}' }],
  ['the world reaching anything', { 'world/x.ts': "import { r } from './run.ts'\nexport const n = import(String(r))" }],
]

function plantTree(dir, extra) {
  const put = (f, text) => {
    const at = path.join(dir, f)
    fs.mkdirSync(path.dirname(at), { recursive: true })
    if (typeof text === 'object') return fs.symlinkSync(text.link, at)
    const before = fs.existsSync(at) ? fs.readFileSync(at, 'utf8') : ''
    fs.writeFileSync(at, `${before}${text}\n`)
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
