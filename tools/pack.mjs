#!/usr/bin/env node
// The packed install's core (spec/SHELL.md 2.13): fero's TypeScript as one npm package, with `data`
// 5 inside it. Run: node tools/pack.mjs [--addon <file>] [--world <file>]   build
// target/pack/fero/ and its tarball
//      node tools/pack.mjs --test [the same]    the build, then the install test
//      node tools/pack.mjs --selftest           each gate seen to bite on a planted mistake
//
// The build: the import cones of the entries below, walked from the stripped text, each `.ts`
// file type-stripped file for file by Node's stripTypeScriptTypes (strip mode: types become
// spaces, nothing else moves, so a stack trace's line and column are the source's), each `.ts`
// specifier written as `.js`, as data's own build does. `data` is the checkout tools/data.mjs
// pins (DATA_DIR, or `data` next to this repo; clean and at the pin), a copy built by its own build.mjs,
// packed by `npm pack` and unpacked into the package's node_modules/data, a bundled dependency,
// so an install needs no registry. `--addon` puts a built addon at native/linux-x64/fero.node;
// what ships is built `cargo build --profile ship -p node` (target/ship/libfero_node.so, V5-73).
// `--world` puts the module of an app's test world (spec/WORLD.md 5; crates/wasm/solo.sh builds
// it) at native/world.wasm.
// Gates after the build: every module passes `node --check`, no `.ts` specifier survives,
// every bare specifier is `data` or a `node:` built-in, every relative one a file inside the
// package, and no dependency but `data`. The static specifiers are read by V8's own parser
// (vm.SourceTextModule, so the tool runs itself again with --experimental-vm-modules), never
// by a pattern a comment or a line break can fool; a dynamic import must be a literal relative
// path or a literal `node:` built-in (spec/SHELL.md 2.12), but the one in debug/app.js that loads
// the app's own file to run its call again (debug/DESIGN.md 2.4), and code that loads by any other road
// (require, import.meta.resolve, dlopen) stops the build, but `dlopen` in server/line.js, the
// addon's loader (spec/SHELL.md 2.8), the one place allowed.
//
// The types (spec/TYPES.md): TypeScript writes the declarations of Node's entry, what is marked
// `@internal` left out, and those the entry reaches go in beside their modules. A page's code reads
// the same ones, so a page may take its types from the server's file.
//
// The example of three servers (spec/SHELL.md 2.12) is stripped beside the package, into
// target/pack/examples/, file for file with the checks' lib.ts, as a user's copy of it: a path to
// `server/index.ts` becomes `fero`, one to a file of the copy ends `.js`, and any other specifier
// but a `node:` built-in stops the build (the walls' wall 5 holds the source).
//
// The test: the tarball installed by `npm install --offline` in a fresh folder outside the
// repo, and each entry imported there with plain `node`, no flags, on Node 22 (NODE22, or the
// Node that runs this tool) and on Node 26 (NODE26; with none named the test says so). With
// --addon, the check also starts a server through the packed loader, from the installed
// package, outside the repo: so the addon it loads is the packed one; and the example's check
// runs there with plain `node`, its three servers and its client on the installed package. With
// --world, a test's own world runs there: an open, a write whose row ends, the time moved. Then
// the command: `fero init` in an empty folder, `fero run`, the starter's client, `fero get` and `fero debug`.
// Last the types: types/'s right and wrong lines, naming `fero`, are checked there as Node's code
// and as a bundled page's.
//
// The self test copies server/, client/src/, cli/, debug/ and the example to a scratch folder, plants
// one mistake at a time in a server file (or an example's) and runs the build there: each plant must fail by the gate named beside it,
// and comments and strings that name paths must build green.
//
// It ends `ok pack: ...` (`ok pack selftest: ...`) or `FAIL pack: <why>`. Plain Node, nothing installed.
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { stripTypeScriptTypes } from 'node:module'
import vm from 'node:vm'
import { execFileSync, spawn, spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'
import { compiler } from './tsc.mjs'

// V8's module parser is behind a flag: run again with it, and without the experimental notes.
if (vm.SourceTextModule === undefined) {
  try {
    execFileSync(process.execPath, ['--experimental-vm-modules', '--disable-warning=ExperimentalWarning', fileURLToPath(import.meta.url), ...process.argv.slice(2)], { stdio: 'inherit' })
    process.exit(0)
  } catch (e) {
    process.exit(typeof e.status === 'number' ? e.status : 1)
  }
}

/**
 * The package's entries (spec/SHELL.md 2.12): on Node, what an example imports,
 * `server/index.ts` (`fero`, with `fero.spawn` and `fero.derive` on it); in any other place, a page's open, `client/src/web.ts` (spec/BROWSER.md 4).
 */
const EXPORTS = { '.': { types: './server/index.d.ts', node: './server/index.js', default: './client/src/web.js' } }
/** The command, `fero` (cli/DESIGN.md), the file it loads into each server it starts, and the process `fero debug` runs a call again in. */
const BIN = { fero: './cli/index.js' }
const LOADED = ['./cli/copy.js', './debug/child.js']
/** What each entry must export, checked by the test. */
const MUST = {
  './server/index.js': ['fero', 'FeroError'],
  './client/src/web.js': ['fero', 'FeroError', 'op'],
}
/** The example the test runs in the installed folder, and its files. */
const EXAMPLE = 'examples/20-kill-a-server'
const EXAMPLE_FILES = ['examples/lib.ts', ...['server.ts', 'till.ts', 'check.ts'].map((f) => `${EXAMPLE}/${f}`)]
/** What makes the example's folder a project of its own. */
const EXAMPLE_HOME = `${EXAMPLE}/package.json`
/** The command as the checks' lib.ts names it, and as the installed package has it. */
const COMMAND = ['../cli/index.ts', '../node_modules/fero/cli/index.js']
const ENTRY = 'server/index.ts'
/** The lines that say what the types let through (spec/TYPES.md), and what these name `fero` by here. */
const TYPE_LINES = ['right.ts', 'wrong.ts', 'page.ts']
const TYPE_ENTRIES = [`../${ENTRY}`, '../client/src/web.ts']
/** A test version: publishing, and the version it carries, are the owner's (BUILD 4.4). */
const VERSION = '0.0.0-test'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const out = path.join(root, 'target', 'pack')
const pkgDir = path.join(out, 'fero')
const argv = process.argv.slice(2)
const testing = argv.includes('--test')
/** The file `name` names, taken off the arguments, or null with no such argument. */
const fileArg = (name) => {
  const i = argv.indexOf(name)
  if (i < 0) return null
  const [, file] = argv.splice(i, 2)
  return file === undefined || file.startsWith('--') ? fail(`${name} needs a file`) : path.resolve(file)
}
const addon = fileArg('--addon'), world = fileArg('--world')
for (const a of argv) if (a !== '--test' && a !== '--selftest') fail(`unknown argument ${a}`)

function fail (why) {
  console.log(`FAIL pack: ${why}`)
  process.exit(1)
}
/** Scratch folders outside the repo, removed however the run ends. */
const scratches = []
process.on('exit', () => { for (const d of scratches) fs.rmSync(d, { recursive: true, force: true }) })
const scratchDir = (prefix) => {
  const d = fs.mkdtempSync(path.join(os.tmpdir(), prefix))
  scratches.push(d)
  return d
}

/** A module's specifiers: the static ones by V8's parser, the dynamic ones only as literal paths or `node:` built-ins. */
const DYNAMIC_ANY = /\bimport\s*\(/g
const DYNAMIC = /\bimport\s*\(\s*(['"])(\.\.?\/[^'"\n]+|node:[a-z_]+(?:\/[a-z_]+)*)\1\s*\)/g
const OTHER_ROAD = /\brequire\s*\(|\bcreateRequire\b|\bimport\.meta\.resolve\b|\bdlopen\b/
/** The addon's loader, the one module that may name `dlopen`, and the roads still closed there. */
const LOADER = 'server/line.js'
const LOADER_ROAD = /\brequire\s*\(|\bcreateRequire\b|\bimport\.meta\.resolve\b/
/** The debugger's loader of the app's own file, the one module with an import by a name, and that import: no other may stand beside it. */
const APP = 'debug/app.js', APP_IMPORT = 'import(pathToFileURL(file).href)'
function specifiers (js, rel) {
  let mod
  try {
    mod = new vm.SourceTextModule(js, { identifier: rel })
  } catch (e) {
    fail(`${rel} cannot be parsed: ${String(e.message).split('\n')[0]}`)
  }
  const fixed = mod.moduleRequests?.map(r => r.specifier) ?? mod.dependencySpecifiers
  const dynamic = [...js.matchAll(DYNAMIC)].map(m => m[2])
  const own = rel.replace(/\.ts$/, '.js') === APP && js.includes(APP_IMPORT) ? 1 : 0
  if (dynamic.length + own !== [...js.matchAll(DYNAMIC_ANY)].length) fail(`${rel} has a dynamic import that is not a literal relative path or node: built-in`)
  const road = rel.replace(/\.ts$/, '.js') === LOADER ? LOADER_ROAD : OTHER_ROAD
  if (road.test(js)) fail(`${rel} loads code by a road the gates cannot read (${road.exec(js)[0]})`)
  return [...fixed, ...dynamic]
}
const run = (cmd, args, opts = {}) => {
  try {
    return execFileSync(cmd, args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], ...opts })
  } catch (e) {
    const err = String(e.stderr ?? '') + String(e.stdout ?? '')
    fail(`${path.basename(cmd)} ${args.join(' ')}: ${err.split('\n').filter(Boolean).slice(-4).join(' / ') || e.message}`)
  }
}
const walk = (dir, acc = []) => {
  for (const n of fs.readdirSync(dir)) {
    const p = path.join(dir, n)
    if (fs.statSync(p).isDirectory()) walk(p, acc)
    else acc.push(p)
  }
  return acc
}

// ── data, at the pin tools/data.mjs holds ───────────────────────────────────────
const pinText = fs.readFileSync(path.join(root, 'tools', 'data.mjs'), 'utf8')
const PIN = /export const PIN = '([0-9a-f]{40})'/.exec(pinText)?.[1] ?? fail('no PIN in tools/data.mjs')
const dataDir = path.resolve(process.env.DATA_DIR ?? path.join(root, '..', 'data'))
if (argv.includes('--selftest')) selftest()
const git = (...args) => run('git', ['-C', dataDir, ...args]).trim()
if (!fs.existsSync(path.join(dataDir, '.git'))) fail(`no git checkout of data at ${dataDir}: set DATA_DIR`)
const head = git('rev-parse', 'HEAD')
if (head !== PIN) fail(`data's checkout is at ${head.slice(0, 12)}, not the pin ${PIN.slice(0, 12)}`)
if (git('status', '--porcelain') !== '') fail(`data's checkout at ${dataDir} has changes: the pin's files must be as committed`)

// ── the build ───────────────────────────────────────────────────────────────────
fs.rmSync(out, { recursive: true, force: true })
fs.mkdirSync(pkgDir, { recursive: true })

const quoted = (spec) => new RegExp(`(['"])${spec.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}\\1`, 'g')
const entries = [...new Set([EXPORTS['.'].node, EXPORTS['.'].default, ...Object.values(BIN), ...LOADED])]
const seen = new Set()
const queue = entries.map(e => {
  const f = path.join(root, e.replace(/\.js$/, '.ts'))
  if (!fs.existsSync(f)) fail(`entry ${e} has no source ${path.relative(root, f)}`)
  return f
})
let bytes = 0
while (queue.length > 0) {
  const file = queue.pop()
  if (seen.has(file)) continue
  seen.add(file)
  const rel = path.relative(root, file)
  // The product's files only: server/, client/src/, cli/ and debug/, never a test, the world or a tool.
  if (!/^(server|client\/src|cli|debug)\//.test(rel) || /(^|\/)test\//.test(rel) || /\.test\.ts$/.test(rel)) fail(`the cone reaches ${rel}, which is not the product's`)
  let js = ''
  try {
    js = stripTypeScriptTypes(fs.readFileSync(file, 'utf8'), { mode: 'strip' })
  } catch (e) {
    fail(`${rel} cannot be stripped: ${String(e.message).split('\n')[0]}`)
  }
  for (const spec of specifiers(js, rel)) {
    if (!spec.startsWith('.')) continue
    if (!spec.endsWith('.ts')) fail(`${rel} imports ${spec}, which is not a TypeScript source`)
    const dep = path.resolve(path.dirname(file), spec)
    if (!fs.existsSync(dep)) fail(`${rel} imports ${spec}, which does not exist`)
    queue.push(dep)
    js = js.replace(quoted(spec), (_, q) => `${q}${spec.slice(0, -3)}.js${q}`)
  }
  const dest = path.join(pkgDir, rel.replace(/\.ts$/, '.js'))
  fs.mkdirSync(path.dirname(dest), { recursive: true })
  fs.writeFileSync(dest, js)
  bytes += Buffer.byteLength(js)
}

// The example beside the package, as a user's copy of it: its path into the repo is `fero`.
fs.mkdirSync(path.join(out, EXAMPLE), { recursive: true })
for (const rel of EXAMPLE_FILES) {
  let js = ''
  try {
    js = stripTypeScriptTypes(fs.readFileSync(path.join(root, rel), 'utf8'), { mode: 'strip' })
  } catch (e) {
    fail(`${rel} cannot be stripped: ${String(e.message).split('\n')[0]}`)
  }
  for (const spec of specifiers(js, rel)) {
    if (spec.startsWith('node:')) continue
    const to = spec.startsWith('.') ? path.posix.join(path.posix.dirname(rel), spec) : spec
    if (to !== ENTRY && !EXAMPLE_FILES.includes(to)) fail(`the example's ${rel} imports ${spec}: an example imports only node: built-ins, ${ENTRY}, its own files and, in its check, lib.ts`)
    js = js.replace(quoted(spec), (_, q) => `${q}${to === ENTRY ? 'fero' : `${spec.slice(0, -3)}.js`}${q}`)
  }
  if (rel === EXAMPLE_FILES[0]) {
    if (!quoted(COMMAND[0]).test(js)) fail(`${rel} does not name the command as ${COMMAND[0]}`)
    js = js.replace(quoted(COMMAND[0]), (_, q) => `${q}${COMMAND[1]}${q}`)
  }
  fs.writeFileSync(path.join(out, rel.replace(/\.ts$/, '.js')), js)
}
fs.copyFileSync(path.join(root, EXAMPLE_HOME), path.join(out, EXAMPLE_HOME))

// data's own build and its own pack, unpacked as the bundled copy. They run on a copy of the pin's
// files: the checkout's dist/ is what the tests that may run beside this one load.
const scratch = scratchDir('fero-pack-data-')
const dataCopy = path.join(scratch, 'data')
fs.mkdirSync(dataCopy)
git('archive', '--output', path.join(scratch, 'data.tar'), 'HEAD')
run('tar', ['-xf', path.join(scratch, 'data.tar'), '-C', dataCopy])
run(process.execPath, ['build.mjs'], { cwd: dataCopy })
const dataTgz = path.join(scratch, run('npm', ['pack', '--silent', '--pack-destination', scratch], { cwd: dataCopy }).trim().split('\n').pop())
const dataOut = path.join(pkgDir, 'node_modules', 'data')
fs.mkdirSync(dataOut, { recursive: true })
run('tar', ['-xzf', dataTgz, '-C', dataOut, '--strip-components=1'])
const dataPkg = JSON.parse(fs.readFileSync(path.join(dataOut, 'package.json'), 'utf8'))
if (dataPkg.name !== 'data') fail(`the bundled package is ${dataPkg.name}, not data`)

if (addon !== null) {
  if (!fs.existsSync(addon) || !fs.statSync(addon).isFile()) fail(`--addon names ${addon}, which is not a file`)
  // A test build of the addon (spec/SHELL.md 5.5, "The rows on the addon"): only the cargo feature
  // `pins` puts its switches' names in the binary, and no packed install may hold one.
  if (fs.readFileSync(addon).includes('FERO_PINS_')) fail(`--addon names ${addon}, an addon built with the test feature pins`)
  // Nor TLS (spec/SHELL.md 2.11): only `io`'s feature `tls-timing` brings `rustls`, whose name its
  // code holds.
  if (fs.readFileSync(addon).includes('rustls')) fail(`--addon names ${addon}, an addon built with the test feature tls-timing`)
  fs.mkdirSync(path.join(pkgDir, 'native', 'linux-x64'), { recursive: true })
  fs.copyFileSync(addon, path.join(pkgDir, 'native', 'linux-x64', 'fero.node'))
}
if (world !== null) {
  // The same crate builds the simulator's module, under the same name: only this one ships.
  let names = []
  try { names = WebAssembly.Module.exports(new WebAssembly.Module(fs.readFileSync(world))).map((e) => e.name) } catch { /* no module at all */ }
  if (!names.includes('solo_begin') || names.some((n) => n.startsWith('full_'))) fail(`--world names ${world}, which is no test world's module`)
  fs.mkdirSync(path.join(pkgDir, 'native'), { recursive: true })
  fs.copyFileSync(world, path.join(pkgDir, 'native', 'world.wasm'))
}

const pkg = {
  name: 'fero',
  version: VERSION,
  description: 'fero v5: a test package of the packed install, never published.',
  // A guard: npm refuses to publish a private package. Publishing is the owner's.
  private: true,
  license: 'MIT',
  type: 'module',
  engines: { node: '>=22.18' },
  exports: EXPORTS,
  bin: BIN,
  files: ['server', 'client', 'cli', 'debug', ...(addon !== null || world !== null ? ['native'] : [])],
  dependencies: { data: dataPkg.version },
  bundleDependencies: ['data'],
}
fs.writeFileSync(path.join(pkgDir, 'package.json'), JSON.stringify(pkg, null, 2) + '\n')

// ── the gates ───────────────────────────────────────────────────────────────────
const own = walk(pkgDir).filter(f => !f.startsWith(path.join(pkgDir, 'node_modules') + path.sep) && f.endsWith('.js'))
for (const f of own) {
  const rel = path.relative(pkgDir, f)
  const txt = fs.readFileSync(f, 'utf8')
  for (const s of specifiers(txt, rel)) {
    if (s.startsWith('.')) {
      if (s.endsWith('.ts')) fail(`a .ts specifier survived in ${rel}: ${s}`)
      const to = path.resolve(path.dirname(f), s)
      if (!to.startsWith(pkgDir + path.sep) || !fs.existsSync(to)) fail(`${rel} imports ${s}, which is not in the package`)
    } else if (s !== 'data' && !s.startsWith('node:')) fail(`${rel} imports ${s}: only data and node: built-ins may be named`)
  }
  run(process.execPath, ['--check', f])
}
for (const e of entries) if (!fs.existsSync(path.join(pkgDir, e))) fail(`entry ${e} was not emitted`)
if (Object.keys(pkg.dependencies).join() !== 'data') fail('the package declares a dependency other than data')

// ── the types ───────────────────────────────────────────────────────────────────
const tsc = compiler(fail)
const declared = scratchDir('fero-pack-types-')
const checked = (config, cwd) => {
  const { errors, wrong } = tsc.check(config, cwd)
  if (errors.length > 0) fail(`the types: ${errors.slice(0, 3).join(' / ')}`)
  return wrong
}
fs.writeFileSync(path.join(declared, 'tsconfig.json'), JSON.stringify({
  compilerOptions: {
    target: 'es2023', module: 'nodenext', lib: ['es2023', 'dom', 'dom.iterable'], types: ['node'], strict: true,
    noCheck: true, declaration: true, emitDeclarationOnly: true, stripInternal: true, rewriteRelativeImportExtensions: true,
    rootDir: root, outDir: path.join(declared, 'out'), paths: { data: [path.join(dataOut, 'types', 'public.d.ts')] },
  },
  files: [path.join(root, ENTRY)],
}))
checked(path.join(declared, 'tsconfig.json'), declared)
let typeBytes = 0
const typeFiles = new Set([EXPORTS['.'].types.slice(2)])
for (const rel of typeFiles) {
  let text = fs.readFileSync(path.join(declared, 'out', rel), 'utf8')
  for (const [, spec] of text.matchAll(/(?:\bfrom |\bimport\()['"]([^'"]+)['"]/g)) {
    if (!spec.startsWith('.')) {
      if (spec !== 'data' && !spec.startsWith('node:')) fail(`${rel} names ${spec}: only data and node: built-ins may be named`)
      continue
    }
    typeFiles.add(path.posix.join(path.posix.dirname(rel), spec.replace(/\.[jt]s$/, '.d.ts')))
    text = text.replace(quoted(spec), (_, q) => `${q}${spec.replace(/\.ts$/, '.js')}${q}`)
  }
  fs.writeFileSync(path.join(pkgDir, rel), text)
  typeBytes += Buffer.byteLength(text)
}

const tgzName = run('npm', ['pack', '--silent', '--pack-destination', out], { cwd: pkgDir }).trim().split('\n').pop()
const tgz = path.join(out, tgzName)
const packed = run('tar', ['-tzf', tgz]).split('\n').filter(Boolean)
if (!packed.includes('package/node_modules/data/package.json')) fail('the tarball does not carry data')
const built = `${own.length} modules (${Math.round(bytes / 1024)} KiB), ${typeFiles.size} type files (${Math.round(typeBytes / 1024)} KiB), data ${dataPkg.version} at ${PIN.slice(0, 12)} inside, ${packed.length} files in ${path.relative(root, tgz)}`
const addonText = addon === null ? 'addon: none' : testing ? 'addon packed, and a server started through the packed loader' : 'addon put in'
const worldText = world === null ? 'test world: none' : `test world of ${Math.round(fs.statSync(world).size / 1024)} KiB ${testing ? 'packed, and a test run in one' : 'put in'}`
if (!testing) {
  console.log(`ok pack: built, ${built}; ${addonText}; ${worldText}`)
  process.exit(0)
}

// ── the test: a fresh folder outside the repo, the tarball installed offline, each entry imported ──
const major = (node) => Number(/^v(\d+)\./.exec(run(node, ['--version']).trim())?.[1])
const nodes = [['NODE22', process.env.NODE22 ?? process.execPath, 22]]
if (process.env.NODE26) nodes.push(['NODE26', process.env.NODE26, 26])
for (const [name, node, want] of nodes) if (major(node) !== want) fail(`${name} names ${node}, which is not Node ${want}`)

const home = scratchDir('fero-pack-test-')
fs.writeFileSync(path.join(home, 'package.json'), JSON.stringify({ name: 'fero-pack-test', private: true, type: 'module' }) + '\n')
run('npm', ['install', '--offline', '--no-audit', '--no-fund', '--silent', tgz], { cwd: home })
const at = path.join(home, 'node_modules', 'fero')
const bundled = path.join(at, 'node_modules', 'data', 'package.json')
if (!fs.existsSync(bundled)) fail('the installed package has no bundled data')
if (fs.existsSync(path.join(home, 'node_modules', 'data'))) fail('the install put a second data beside fero')

const check = `
import assert from 'node:assert/strict'
import { pathToFileURL } from 'node:url'
const MUST = ${JSON.stringify(MUST)}
const at = ${JSON.stringify(at + path.sep)}
const viaName = await import('fero')
for (const k of MUST['./server/index.js']) assert.equal(typeof viaName[k], 'function', 'fero on Node exports ' + k)
for (const k of ['spawn', 'derive', 'world']) assert.equal(typeof viaName.fero[k], 'function', 'fero.' + k + ' is there')
for (const k of ['startShell', 'stopShell', 'health', 'startClient', 'stopClient', 'derive']) assert.equal(viaName[k], undefined, 'the entry no longer exports ' + k)
for (const [file, names] of Object.entries(MUST)) {
  const m = await import(pathToFileURL(at + file.slice(2)).href)
  for (const k of names) assert.notEqual(m[k], undefined, file + ' exports ' + k)
}
const data = await import(pathToFileURL(at + 'node_modules/data/dist/api/index.js').href)
assert.equal(typeof data.$, 'function', 'the bundled data loads')
if (${addon !== null}) {
  // The packed addon, through the packed loader: a one-host server started, its health read, stopped.
  const fs = await import('node:fs'), os = await import('node:os'), path = await import('node:path'), net = await import('node:net')
  const port = await new Promise((ok) => { const s = net.createServer(); s.listen(0, '127.0.0.1', () => { const p = s.address().port; s.close(() => ok(p)) }) })
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-pack-addon-'))
  const { startLine, stopLine, lineRoom, line } = await import(pathToFileURL(at + 'server/line.js').href)
  startLine({ project: 'pack', hosts: ['127.0.0.1:' + port], me: 0, dir }, () => {})
  const room = lineRoom()
  assert.ok(room === null || room.length === 1 << 20, 'the take room is 1 MiB')
  const buf = new Uint8Array(4096)
  assert.ok(line().health(buf) > 0, 'health has its journal row')
  stopLine()
  fs.rmSync(dir, { recursive: true, force: true })
}
if (${world !== null}) {
  // An app's own test, in a world of its own.
  const { fero } = viaName
  const w = fero.world()
  await fero('seats', { server: true })
  const seats = await fero('seats')
  await seats.data.a1.set('ada', { ttl: '10m' })
  await w.advance('9m')
  assert.equal(await seats.data.a1.get(), 'ada')
  await w.advance('1m')
  assert.equal(await seats.data.a1.get(), undefined)
  await w.close()
}
console.log('ok')
`
fs.writeFileSync(path.join(home, 'check.mjs'), check)
fs.cpSync(path.join(out, 'examples'), path.join(home, 'examples'), { recursive: true })
const ran = []
const examples = []
const commands = []
for (const [, node] of nodes) {
  // FERO_ADDON and FERO_SOLO cleared: the packed files must be found with no word of where.
  const env = { ...process.env, FERO_ADDON: '', FERO_SOLO: '' }
  const said = run(node, ['check.mjs'], { cwd: home, env }).trim()
  if (said !== 'ok') fail(`the check on ${node} said: ${said}`)
  const version = run(node, ['--version']).trim()
  ran.push(version)
  if (addon === null) continue
  // The example's check, with plain node, on the installed package: it ends `ok`.
  const at0 = Date.now()
  const r = spawnSync(node, [`${EXAMPLE}/check.js`], { cwd: home, env, encoding: 'utf8', timeout: 300_000 })
  const last = (r.stdout ?? '').trim().split('\n').pop() ?? ''
  if (r.status !== 0 || last !== 'ok') fail(`the example's check on ${version} ended ${r.status ?? r.signal}: ${(r.stdout ?? '').trim().split('\n').slice(-3).join(' / ')}${r.stderr ? ` / ${r.stderr.trim().split('\n').slice(-2).join(' / ')}` : ''}`)
  examples.push(`${version} in ${((Date.now() - at0) / 1000).toFixed(1)} s`)
  await command(node, env)
  commands.push(version)
}
// The types, as an app's own files meet them: Node's code, and a page's, through a bundler.
const typed = path.join(home, 'types')
fs.mkdirSync(typed)
for (const f of TYPE_LINES) {
  const text = fs.readFileSync(path.join(root, 'types', f), 'utf8')
  if (!TYPE_ENTRIES.some((e) => quoted(e).test(text))) fail(`types/${f} imports fero from no entry`)
  fs.writeFileSync(path.join(typed, f), TYPE_ENTRIES.reduce((t, e) => t.replace(quoted(e), "'fero'"), text))
}
const compilerOptions = { target: 'es2023', lib: ['es2023', 'dom', 'dom.iterable'], types: ['node'], strict: true, noEmit: true, allowImportingTsExtensions: true }
const wrong = [['nodenext', 'nodenext', ['right.ts', 'wrong.ts']], ['esnext', 'bundler', TYPE_LINES]].map(([module, moduleResolution, files]) => {
  fs.writeFileSync(path.join(typed, 'tsconfig.json'), JSON.stringify({ compilerOptions: { ...compilerOptions, module, moduleResolution }, files }))
  return checked(path.join(typed, 'tsconfig.json'), typed)
})
const alone = process.env.NODE26 ? '' : ' (Node 22 alone: name Node 26 by NODE26)'
const exampleText = addon === null ? 'the example\'s check needs --addon' : `the example's check ok on ${examples.join(' and ')}`
const commandText = addon === null ? 'the command needs --addon' : `fero init, run and the starter's client ok on ${commands.join(' and ')}`
console.log(`ok pack: ${built}; installed offline and imported on ${ran.join(' and ')}${alone}; ${addonText}; ${worldText}; ${exampleText}; ${commandText}; its types hold on Node and in a bundled page, ${wrong[0]} wrong lines refused in each`)

/**
 * The installed command, as a new user types it (cli/DESIGN.md 1.2): `fero init` in an empty folder
 * of the install, `fero run`, the starter's own client by plain node, a row read by `fero get`, a
 * method that the user adds called by `fero call`, and, once the run has ended, `fero debug`: what
 * was asked of the row, and the call run again, as it was and with other code.
 */
async function command (node, env) {
  const dir = path.join(home, 'my shop')
  fs.rmSync(dir, { recursive: true, force: true })
  fs.mkdirSync(dir)
  const own = { ...env, HOME: dir }
  const fero = path.join(home, 'node_modules', '.bin', 'fero')
  const say = (...words) => run(node, words, { cwd: dir, env: own, timeout: 60_000 }).trim()
  const wrote = say(fero, 'init')
  for (const f of ['package.json', 'server.ts', 'client.ts']) if (!wrote.includes(`wrote  ${f}`)) fail(`fero init wrote no ${f}: ${wrote}`)
  const sells = (less) => `import { fero } from 'fero'\nawait fero('shop', { server: true, methods: { sell: { at: 'row', run: async (n, ctx) => { await ctx.at.set({ left: ${less} - n }) } } } })\n`
  fs.appendFileSync(path.join(dir, 'server.ts'), sells(9).replace(/^import.*\n/, ''))
  fs.writeFileSync(path.join(dir, 'next.ts'), sells(8))
  const r = spawn(node, [fero, 'run'], { cwd: dir, env: own, stdio: ['ignore', 'pipe', 'pipe'] })
  let out = ''
  const ended = new Promise((resolve) => { r.once('close', resolve) })
  const ready = new Promise((resolve) => {
    for (const s of [r.stdout, r.stderr]) s.setEncoding('utf8').on('data', (d) => { out += d; if (/^ready /m.test(out)) resolve(true) })
    void ended.then(() => { resolve(false) })
    setTimeout(resolve, 30_000, false).unref()
  })
  try {
    if (!await ready) fail(`fero run was not ready: ${out.trim().split('\n').slice(-4).join(' / ')}`)
    const said = say('client.ts')
    if (said !== "{ item: 'tea', qty: 2 }") fail(`the starter's client said ${said}`)
    const row = say(fero, 'get', 'orders', 'o-1', '--json')
    if (row !== '{"item":"tea","qty":2}') fail(`fero get said ${row}`)
    say(fero, 'call', 'shop', 'tea', 'sell', '2')
  } finally {
    r.kill('SIGINT')
  }
  const code = await ended
  if (code !== 0) fail(`fero run ended ${code} at Ctrl-C: ${out.trim().split('\n').slice(-3).join(' / ')}`)
  const told = say(fero, 'debug', 'orders', 'o-1')
  if (!/^#1 .* done$/m.test(told)) fail(`fero debug said ${told}`)
  for (const [words, want] of [['run 1', /server\.ts: the same$/m], ...(world === null ? [] : [['run 1 --with next.ts', /now +set \{ "left": 6 \}$/m]])]) {
    const again = say(fero, 'debug', 'shop', 'tea', '--do', words)
    if (!want.test(again)) fail(`fero debug's ${words} said ${again}`)
  }
}

/**
 * The plants: a line put at the end of server/items.ts (or of the file named fourth), and the
 * words its FAIL must hold, or `ok`.
 */
function selftest () {
  const PLANTS = [
    ['a bare import', "import _x from 'lodash'", 'only data and node:'],
    ['an import after code on its line', "export const zz = 1; import 'evilsame'", 'only data and node:'],
    ['a comment inside an import', "import {\n  a, // a note\n  b\n} from 'evilml'", 'only data and node:'],
    ['export * from a package', "export * from 'evilstar'", 'only data and node:'],
    ['import() with options', "export const f = () => import('evildyn', { with: {} })", 'not a literal relative path'],
    ['import() of a template', 'export const f = () => import(`eviltpl`)', 'not a literal relative path'],
    ['import() of a name', 'export const f = (n) => import(n)', 'not a literal relative path'],
    ['import() of a bare name', "export const f = () => import('evilbare')", 'not a literal relative path'],
    ['import() of a made node: name', "export const f = (n) => import('node:' + n)", 'not a literal relative path'],
    ['import() of a node: built-in', "export const f = () => import('node:fs')", 'ok'],
    ['createRequire', "export const f = () => createRequire(import.meta.url)('evilreq')", 'by a road'],
    ['import.meta.resolve', "export const f = () => import.meta.resolve('x')", 'by a road'],
    ['dlopen outside the loader', "export const f = (m: object) => process.dlopen(m, 'x')", 'cannot read (dlopen)'],
    ['createRequire in the loader', "export const f = () => createRequire(import.meta.url)('x')", 'cannot read (createRequire)', 'server/line.ts'],
    ['require in the loader', "export const f = () => require('x')", 'cannot read (require', 'server/line.ts'],
    ['import.meta.resolve in the loader', "export const f = () => import.meta.resolve('x')", 'cannot read (import.meta.resolve)', 'server/line.ts'],
    ['a second import by a name in the debugger\'s loader', 'export const f = (file: string) => import(pathToFileURL(file).href)', 'not a literal relative path', 'debug/app.ts'],
    ['a second dlopen in the loader', "export const g = (m: object) => process.dlopen(m, 'y')", 'ok', 'server/line.ts'],
    ['a path out of the package', "export const f = () => import('../../tools/data.mjs')", 'not a TypeScript source'],
    ['a missing file', "export const f = () => import('./nothere.ts')", 'does not exist'],
    ['a world file', "import { w } from '../world/w.ts'", "not the product's"],
    ['a syntax error', 'export const bad = (', 'cannot be stripped'],
    ['a type from a package', "export type { Z } from 'eviltype'", 'only data and node:', 'server/types.ts'],
    ['a comment naming paths', "// see './world/run.ts' and import x from 'y'", 'ok'],
    ['a block comment with an import', "/*\nimport x from 'y'\n*/", 'ok'],
    ['a string naming a path', "export const s = 'see ./world/run.ts'", 'ok'],
    ['nothing', '', 'ok'],
    ['an example importing inside the package', "import { fero as f } from '../../server/open.ts'", "the example's examples/20-kill-a-server/till.ts imports ../../server/open.ts", `${EXAMPLE}/till.ts`],
    ['an example importing a package', "import _y from 'lodash'", "the example's examples/20-kill-a-server/check.ts imports lodash", `${EXAMPLE}/check.ts`],
  ]
  const copy = scratchDir('fero-pack-self-')
  for (const d of ['server', path.join('client', 'src'), 'cli', 'debug', ...EXAMPLE_FILES, EXAMPLE_HOME]) fs.cpSync(path.join(root, d), path.join(copy, d), { recursive: true })
  fs.mkdirSync(path.join(copy, 'tools'))
  for (const f of ['pack.mjs', 'data.mjs', 'tsc.mjs']) fs.copyFileSync(path.join(root, 'tools', f), path.join(copy, 'tools', f))
  fs.mkdirSync(path.join(copy, 'world'))
  fs.writeFileSync(path.join(copy, 'world', 'w.ts'), 'export const w = 1\n')
  const bases = new Map()
  for (const [name, line, want, file = 'server/items.ts'] of PLANTS) {
    const target = path.join(copy, file)
    if (!bases.has(target)) bases.set(target, fs.readFileSync(target, 'utf8'))
    for (const [t, b] of bases) fs.writeFileSync(t, b)
    fs.writeFileSync(target, `${bases.get(target)}\n${line}\n`)
    let said = ''
    try {
      said = execFileSync(process.execPath, [path.join(copy, 'tools', 'pack.mjs')], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], env: { ...process.env, DATA_DIR: dataDir } })
    } catch (e) {
      said = String(e.stdout ?? '')
    }
    const last = said.trim().split('\n').pop() ?? ''
    const good = want === 'ok' ? last.startsWith('ok pack') : last.startsWith('FAIL pack') && last.includes(want)
    if (!good) fail(`selftest: ${name} gave "${last}", not ${want === 'ok' ? 'ok' : `a FAIL naming "${want}"`}`)
  }
  // The addon's gate: a file that names a switch of the test feature `pins`, or `rustls`, is
  // refused, and one that names neither is packed.
  for (const [name, bytes, want, as = '--addon'] of [['an addon built with pins', 'ELF..FERO_PINS_LEAD..', 'built with the test feature pins'], ['an addon built with tls-timing', 'ELF..rustls::conn..', 'built with the test feature tls-timing'], ['an addon without pins', 'ELF..fero..', 'ok'], ['a world that is no module', 'ELF..fero..', 'no test world\'s module', '--world']]) {
    for (const [t, b] of bases) fs.writeFileSync(t, b)
    const file = path.join(copy, 'addon.node')
    fs.writeFileSync(file, bytes)
    let said = ''
    try {
      said = execFileSync(process.execPath, [path.join(copy, 'tools', 'pack.mjs'), as, file], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], env: { ...process.env, DATA_DIR: dataDir } })
    } catch (e) {
      said = String(e.stdout ?? '')
    }
    const last = said.trim().split('\n').pop() ?? ''
    const good = want === 'ok' ? last.startsWith('ok pack') : last.startsWith('FAIL pack') && last.includes(want)
    if (!good) fail(`selftest: ${name} gave "${last}", not ${want === 'ok' ? 'ok' : `a FAIL naming "${want}"`}`)
  }
  console.log(`ok pack selftest: ${PLANTS.filter(p => p[2] !== 'ok').length + 3} plants failed by their gates, ${PLANTS.filter(p => p[2] === 'ok').length + 1} good builds green`)
  process.exit(0)
}
