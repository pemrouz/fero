#!/usr/bin/env node
// The walls (server/DESIGN.md 1, gate 14): what server/, client/ and world/ may reach.
//
//   node tools/walls.mjs                 check the repo; ends "ok walls: ..."
//   node tools/walls.mjs --root <dir>    check a copy laid out like the repo
//   node tools/walls.mjs --selftest      plant each break in a small tree; every plant must
//                                        break its wall and no other, the clean tree must pass
//
// The four walls, as the server page draws them:
//   1. server/ and client/ never import world/, the test world; client/ never imports server/,
//      since a browser loads client/ alone.
//   2. Only server/line.ts names the line: in server/, but server/test/, no other file puts one
//      in place (installLine, uninstallLine) or loads native code (a .node file, dlopen,
//      createRequire), so the line has one way in. Only server/backing.ts imports `data`: the
//      package `data`, or a path that leaves the repo.
//   3. Only client/src/world.ts reads a clock, a random source or a timer: the recorder page's
//      clock lint (tools/clock-lint.mjs), run here as it is.
//   4. Only three places ask whether a world is on: client/src/world.ts, which says; server/
//      line.ts, the line's install; server/open.ts, the open's binding check. No other file
//      names `worldOn`, or takes world.ts whole (`import * as`, or `import()` of it), and none
//      takes its `install` or `uninstall`, which put a world in place. world/ and the test
//      folders (server/test/, client/test/) are the world's own and are left out of this wall.
//
// It reads code only, through rule-scan's `mask`: a name in a comment or a string is no name,
// and an import is a string after `from`, `import`, `import(`, `require(` or `export ... from`.
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { spawnSync } from 'node:child_process'
import { mask } from './rule-scan.mjs'
import { lint as clockLint } from './clock-lint.mjs'

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const ROOTS = ['server', 'client', 'world']
const CODE = /\.(?:ts|mts|cts|tsx|js|mjs|cjs|jsx)$/
const WORLD_FILE = 'client/src/world.ts'
const ASKS = new Set([WORLD_FILE, 'server/line.ts', 'server/open.ts'])
const TESTS = /^(?:world\/|server\/test\/|client\/test\/)/

// Every code file under the roots, as paths from `root` with `/`; a loop of links is read once.
export function sources(root) {
  const out = []
  const seen = new Set()
  const walk = rel => {
    const real = fs.realpathSync(path.join(root, rel))
    if (seen.has(real)) return
    seen.add(real)
    for (const name of fs.readdirSync(path.join(root, rel))) {
      if (name === 'node_modules' || name.startsWith('.')) continue
      const r = `${rel}/${name}`
      const st = fs.statSync(path.join(root, r))
      if (st.isDirectory()) walk(r)
      else if (st.isFile() && CODE.test(name) && !name.endsWith('.d.ts')) out.push(r)
    }
  }
  for (const r of ROOTS) if (fs.existsSync(path.join(root, r))) walk(r)
  return out.sort()
}

const lineOf = (text, at) => text.slice(0, at).split('\n').length

// A file's code, which places are strings, and what it imports: { code, strings, imports:
// [{ spec, line, how, names }] }. `how` is
// 'static' (import or export from), 'all' (import * as), or 'dynamic' (import() or require()).
export function read(src) {
  const strings = new Uint8Array(src.length)
  const code = mask(src, false, strings)
  const imports = []
  for (let k = 0; k < src.length; k++) {
    if (!strings[k] || (k > 0 && strings[k - 1]) || !`'"\``.includes(src[k])) continue
    let end = k + 1
    while (end < src.length && strings[end] && src[end] !== src[k]) { if (src[end] === '\\') end++; end++ }
    const spec = src.slice(k + 1, end)
    // The code before the string, back to the start of its statement.
    const before = code.slice(Math.max(0, code.lastIndexOf(';', k - 1) + 1), k)
    let how = ''
    if (/(?<![\w$.])(?:import|require)\s*\(\s*$/.test(before)) how = 'dynamic'
    else if (/(?<![\w$.])import\s*\*\s*as\s+[\w$]+\s+from\s*$/.test(before)) how = 'all'
    else if (/(?<![\w$.])(?:from|import)\s*$/.test(before)) how = 'static'
    if (!how) continue
    const braces = /\{([^{}]*)\}\s*from\s*$/.exec(before)
    const names = braces ? braces[1].split(',').map(n => n.trim().replace(/^type\s+/, '').split(/\s+as\s+/)[0].trim()).filter(Boolean) : []
    imports.push({ spec, line: lineOf(code, k), how, names })
  }
  return { code, strings, imports }
}

// Where a relative import lands, from the root with `/`; null for a bare one.
const target = (file, spec) => (spec.startsWith('.') ? path.posix.normalize(path.posix.join(path.posix.dirname(file), spec)) : null)
const under = (p, dir) => p !== null && (p === dir || p.startsWith(`${dir}/`))
// Each place `word` stands as a name in code, not in a string.
const names = (code, strings, word) => [...code.matchAll(new RegExp(`(?<![\\w$])${word}(?![\\w$])`, 'g'))].filter(m => !strings[m.index])

// The walls over `root`: { files, problems }, each problem "wall N: file:line: what".
export function walls(root) {
  const files = sources(root)
  const problems = []
  const say = (wall, file, line, what) => problems.push(`wall ${wall}: ${file}:${line}: ${what}`)
  for (const f of files) {
    const { code, strings, imports } = read(fs.readFileSync(path.join(root, f), 'utf8'))
    const test = TESTS.test(f)
    const inServer = under(f, 'server'), inClient = under(f, 'client'), product = inServer && !under(f, 'server/test')
    for (const { spec, line, how, names } of imports) {
      const to = target(f, spec)
      // Wall 1.
      if ((inServer || inClient) && under(to, 'world')) say(1, f, line, `imports ${spec}, in world/`)
      if (inClient && under(to, 'server')) say(1, f, line, `imports ${spec}, in server/`)
      // Wall 2.
      if (product && /\.node$/.test(spec)) say(2, f, line, `loads native code, ${spec}, outside server/line.ts`)
      const data = spec === 'data' || spec.startsWith('data/') || (to !== null && to.startsWith('../'))
      if (product && data && f !== 'server/backing.ts') say(2, f, line, `imports ${spec}, \`data\`, outside server/backing.ts`)
      // Wall 4.
      if (to === WORLD_FILE && !ASKS.has(f) && !test) {
        if (how !== 'static') say(4, f, line, `takes ${WORLD_FILE} whole (${how === 'all' ? 'import * as' : 'import()'})`)
        for (const n of names) if (n === 'install' || n === 'uninstall') say(4, f, line, `takes \`${n}\` from ${WORLD_FILE}, which only world/ and tests may`)
      }
    }
    if (product && f !== 'server/line.ts') {
      for (const w of ['installLine', 'uninstallLine', 'dlopen', 'createRequire']) {
        for (const m of names(code, strings, w)) say(2, f, lineOf(code, m.index), `names \`${w}\` outside server/line.ts`)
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
  console.log(`walls: ${label}: ${files.length} code file${files.length === 1 ? '' : 's'} under ${ROOTS.join('/, ')}/`)
  if (problems.length) {
    console.log(`\nFAILED walls: ${problems.length} problem${problems.length === 1 ? '' : 's'}`)
    for (const p of problems.slice(0, 60)) console.log('  - ' + p)
    return 1
  }
  console.log(`\nok walls: ${files.length} file${files.length === 1 ? '' : 's'}, walls 1 to 4 hold`)
  return 0
}

// --selftest: a small clean tree, then one plant at a time.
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
const PLANTS = [
  [1, 'server/main.ts', "import { r } from '../world/run.ts'"],
  [1, 'server/test/x.test.ts', "import { r } from '../../world/run.ts'"],
  [1, 'client/src/lens.ts', "export const r = import('../../world/run.ts')"],
  [1, 'client/src/lens.ts', "import { installLine } from '../../server/line.ts'"],
  [1, 'client/test/x.test.ts', "import '../../server/main.ts'"],
  [2, 'server/main.ts', 'export const go = (l: never) => installLine(l)'],
  [2, 'server/run.ts', "import { uninstallLine } from './line.ts'"],
  [2, 'server/main.ts', "const addon = require('fero.node')"],
  [2, 'server/main.ts', "export const d = (p: any) => p.dlopen({}, 'x')"],
  [2, 'server/main.ts', "import { createRequire } from 'node:module'"],
  [2, 'server/main.ts', "import { $ } from 'data'"],
  [2, 'server/items.ts', "export { mount } from 'data/seam'"],
  [2, 'server/run.ts', "import * as data from '../../data/api/index.ts'"],
  [3, 'server/main.ts', 'export const t = Date.now()'],
  [3, 'client/src/lens.ts', 'export const r = Math.random()'],
  [4, 'server/main.ts', "import { worldOn } from '../client/src/world.ts'"],
  [4, 'client/src/lens.ts', 'export { worldOn as on } from \'./world.ts\''],
  [4, 'client/src/lens.ts', "import * as w from './world.ts'"],
  [4, 'server/run.ts', "export const w = import('../client/src/world.ts')"],
  [4, 'server/main.ts', "import { install } from '../client/src/world.ts'"],
  [4, 'client/src/lens.ts', "import { now, uninstall } from './world.ts'"],
]

function plantTree(dir, file, line) {
  for (const [f, text] of Object.entries(CLEAN)) {
    fs.mkdirSync(path.dirname(path.join(dir, f)), { recursive: true })
    fs.writeFileSync(path.join(dir, f), text)
  }
  if (file === null) return
  const f = path.join(dir, file)
  fs.mkdirSync(path.dirname(f), { recursive: true })
  const before = fs.existsSync(f) ? fs.readFileSync(f, 'utf8') : ''
  fs.writeFileSync(f, `${before}${line}\n`)
}

function selftest() {
  const missed = []
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'walls-'))
  try {
    const clean = path.join(tmp, 'clean')
    plantTree(clean, null, '')
    const got = walls(clean).problems
    if (got.length) missed.push(`the clean tree breaks a wall: ${got.join('; ')}`)
    PLANTS.forEach(([wall, file, line], i) => {
      const dir = path.join(tmp, `p${i}`)
      plantTree(dir, file, line)
      const got = walls(dir).problems
      const mine = got.filter(p => p.startsWith(`wall ${wall}: ${file}:`))
      if (!mine.length || mine.length !== got.length) missed.push(`wall ${wall} in ${file} (${JSON.stringify(line)}): the check gave ${got.length ? got.join('; ') : 'nothing'}`)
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
  console.log(`ok walls --selftest: ${PLANTS.length} plants, each breaks its wall alone; the clean tree passes`)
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
