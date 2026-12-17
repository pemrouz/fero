#!/usr/bin/env node
// The packed install's core (spec/SHELL.md 2.13, "H10's core, built ahead of H9"): fero's
// TypeScript as one npm package, with `data` 5 inside it.
// Run: node tools/pack.mjs [--addon <file>]           build target/pack/fero/ and its tarball
//      node tools/pack.mjs --test [--addon <file>]    the build, then the install test
//
// The build: the import cones of the entries below, walked from the stripped text, each `.ts`
// file type-stripped file for file by Node's stripTypeScriptTypes (strip mode: types become
// spaces, nothing else moves, so a stack trace's line and column are the source's), each `.ts`
// specifier written as `.js`, as data's own build does. `data` is the checkout tools/data.mjs
// pins (DATA_DIR, or `data` next to this repo; clean and at the pin), built by its own build.mjs,
// packed by `npm pack` and unpacked into the package's node_modules/data, a bundled dependency,
// so an install needs no registry. `--addon` puts a built addon at native/linux-x64/fero.node.
// Gates after the build: every module passes `node --check`, no `.ts` specifier survives,
// every bare specifier is `data` or a `node:` built-in, and no dependency but `data`.
//
// The test: the tarball installed by `npm install --offline` in a fresh folder outside the
// repo, and each entry imported there with plain `node`, no flags, on Node 22 (NODE22, or the
// Node that runs this tool) and on Node 26 (NODE26; with none named the test says so).
//
// It ends `ok pack: ...` or `FAIL pack: <why>`. Plain Node, nothing installed.
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { stripTypeScriptTypes } from 'node:module'
import { execFileSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'

/**
 * The package's entries, until H9 fixes them with what the first example imports: on Node,
 * `fero(name, opts)` (a server marker on a server life, the client's open elsewhere); in any
 * other place, the client's open.
 */
const EXPORTS = { '.': { node: './server/open.js', default: './client/src/index.js' } }
/** What each entry must export, checked by the test. */
const MUST = { './server/open.js': ['fero'], './client/src/index.js': ['open', 'useClient', 'FeroError'] }
/** A test version: publishing, and the version it carries, are the owner's (BUILD 4.4). */
const VERSION = '0.0.0-test'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const out = path.join(root, 'target', 'pack')
const pkgDir = path.join(out, 'fero')
const argv = process.argv.slice(2)
const testing = argv.includes('--test')
const addonAt = argv.indexOf('--addon')
const addonArg = addonAt >= 0 ? argv[addonAt + 1] : undefined
argv.forEach((a, i) => { if (a !== '--test' && a !== '--addon' && i !== addonAt + 1) fail(`unknown argument ${a}`) })
if (addonAt >= 0 && (addonArg === undefined || addonArg.startsWith('--'))) fail('--addon needs a file')
const addon = addonArg !== undefined ? path.resolve(addonArg) : null

function fail (why) {
  console.log(`FAIL pack: ${why}`)
  process.exit(1)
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
const git = (...args) => run('git', ['-C', dataDir, ...args]).trim()
if (!fs.existsSync(path.join(dataDir, '.git'))) fail(`no git checkout of data at ${dataDir}: set DATA_DIR`)
const head = git('rev-parse', 'HEAD')
if (head !== PIN) fail(`data's checkout is at ${head.slice(0, 12)}, not the pin ${PIN.slice(0, 12)}`)
if (git('status', '--porcelain') !== '') fail(`data's checkout at ${dataDir} has changes: the pin's files must be as committed`)

// ── the build ───────────────────────────────────────────────────────────────────
fs.rmSync(out, { recursive: true, force: true })
fs.mkdirSync(pkgDir, { recursive: true })

const SPEC = /(['"])(\.[^'"\n]*?)\.ts\1/g
const entries = [...new Set(Object.values(EXPORTS).flatMap(e => Object.values(e)))]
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
  // The product's files only: server/ and client/src/, never a test, the world or a tool.
  if (!/^(server|client\/src)\//.test(rel) || /(^|\/)test\//.test(rel) || /\.test\.ts$/.test(rel)) fail(`the cone reaches ${rel}, which is not the product's`)
  let js = ''
  try {
    js = stripTypeScriptTypes(fs.readFileSync(file, 'utf8'), { mode: 'strip' })
  } catch (e) {
    fail(`${rel} cannot be stripped: ${String(e.message).split('\n')[0]}`)
  }
  for (const m of js.matchAll(SPEC)) {
    const dep = path.resolve(path.dirname(file), m[2] + '.ts')
    if (!fs.existsSync(dep)) fail(`${rel} imports ${m[2]}.ts, which does not exist`)
    queue.push(dep)
  }
  js = js.replace(SPEC, (_, q, spec) => `${q}${spec}.js${q}`)
  const dest = path.join(pkgDir, rel.replace(/\.ts$/, '.js'))
  fs.mkdirSync(path.dirname(dest), { recursive: true })
  fs.writeFileSync(dest, js)
  bytes += Buffer.byteLength(js)
}

// data's own build, its own pack, unpacked as the bundled copy.
run(process.execPath, ['build.mjs'], { cwd: dataDir })
if (git('status', '--porcelain') !== '') fail('data\'s build left changes in its checkout')
const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-pack-data-'))
const dataTgz = path.join(scratch, run('npm', ['pack', '--silent', '--pack-destination', scratch], { cwd: dataDir }).trim().split('\n').pop())
const dataOut = path.join(pkgDir, 'node_modules', 'data')
fs.mkdirSync(dataOut, { recursive: true })
run('tar', ['-xzf', dataTgz, '-C', dataOut, '--strip-components=1'])
fs.rmSync(scratch, { recursive: true, force: true })
const dataPkg = JSON.parse(fs.readFileSync(path.join(dataOut, 'package.json'), 'utf8'))
if (dataPkg.name !== 'data') fail(`the bundled package is ${dataPkg.name}, not data`)

if (addon !== null) {
  if (!fs.existsSync(addon) || !fs.statSync(addon).isFile()) fail(`--addon names ${addon}, which is not a file`)
  fs.mkdirSync(path.join(pkgDir, 'native', 'linux-x64'), { recursive: true })
  fs.copyFileSync(addon, path.join(pkgDir, 'native', 'linux-x64', 'fero.node'))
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
  files: ['server', 'client', ...(addon !== null ? ['native'] : [])],
  dependencies: { data: dataPkg.version },
  bundleDependencies: ['data'],
}
fs.writeFileSync(path.join(pkgDir, 'package.json'), JSON.stringify(pkg, null, 2) + '\n')

// ── the gates ───────────────────────────────────────────────────────────────────
const STATIC = /^[ \t]*(?:import|export)\s+(?:[\w$*\s,{}]|\bas\b)*?\bfrom\s*(['"])([^'"\n]+)\1/gm
const BARE_IMPORT = /^[ \t]*import\s*(['"])([^'"\n]+)\1/gm
const DYNAMIC = /\bimport\s*\(\s*(['"])([^'"\n]+)\1\s*\)/g
const own = walk(pkgDir).filter(f => !f.startsWith(path.join(pkgDir, 'node_modules') + path.sep) && f.endsWith('.js'))
for (const f of own) {
  const rel = path.relative(pkgDir, f)
  const txt = fs.readFileSync(f, 'utf8')
  if (new RegExp(SPEC.source).test(txt)) fail(`a .ts specifier survived in ${rel}`)
  for (const re of [STATIC, BARE_IMPORT, DYNAMIC]) {
    for (const m of txt.matchAll(re)) {
      const s = m[2]
      if (s.startsWith('.')) {
        if (!fs.existsSync(path.resolve(path.dirname(f), s))) fail(`${rel} imports ${s}, which is not in the package`)
      } else if (s !== 'data' && !s.startsWith('node:')) fail(`${rel} imports ${s}: only data and node: built-ins may be named`)
    }
  }
  run(process.execPath, ['--check', f])
}
for (const e of entries) if (!fs.existsSync(path.join(pkgDir, e))) fail(`entry ${e} was not emitted`)
if (Object.keys(pkg.dependencies).join() !== 'data') fail('the package declares a dependency other than data')

const tgzName = run('npm', ['pack', '--silent', '--pack-destination', out], { cwd: pkgDir }).trim().split('\n').pop()
const tgz = path.join(out, tgzName)
const packed = run('tar', ['-tzf', tgz]).split('\n').filter(Boolean)
if (!packed.includes('package/node_modules/data/package.json')) fail('the tarball does not carry data')
const built = `${own.length} modules (${Math.round(bytes / 1024)} KiB), data ${dataPkg.version} at ${PIN.slice(0, 12)} inside, ${packed.length} files in ${path.relative(root, tgz)}`
const addonText = addon !== null ? 'addon put in, not loaded (its loader is H8\'s)' : 'addon: none (H8)'
if (!testing) {
  console.log(`ok pack: built, ${built}; ${addonText}`)
  process.exit(0)
}

// ── the test: a fresh folder outside the repo, the tarball installed offline, each entry imported ──
const major = (node) => Number(/^v(\d+)\./.exec(run(node, ['--version']).trim())?.[1])
const nodes = [['NODE22', process.env.NODE22 ?? process.execPath, 22]]
if (process.env.NODE26) nodes.push(['NODE26', process.env.NODE26, 26])
for (const [name, node, want] of nodes) if (major(node) !== want) fail(`${name} names ${node}, which is not Node ${want}`)

const home = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-pack-test-'))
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
for (const k of MUST['./server/open.js']) assert.equal(typeof viaName[k], 'function', 'fero on Node exports ' + k)
for (const [file, names] of Object.entries(MUST)) {
  const m = await import(pathToFileURL(at + file.slice(2)).href)
  for (const k of names) assert.equal(typeof m[k], 'function', file + ' exports ' + k)
}
const data = await import(pathToFileURL(at + 'node_modules/data/dist/api/index.js').href)
assert.equal(typeof data.$, 'function', 'the bundled data loads')
console.log('ok')
`
fs.writeFileSync(path.join(home, 'check.mjs'), check)
const ran = []
for (const [, node] of nodes) {
  const said = run(node, ['check.mjs'], { cwd: home }).trim()
  if (said !== 'ok') fail(`the check on ${node} said: ${said}`)
  ran.push(run(node, ['--version']).trim())
}
fs.rmSync(home, { recursive: true, force: true })
const alone = process.env.NODE26 ? '' : ' (Node 22 alone: name Node 26 by NODE26)'
console.log(`ok pack: ${built}; installed offline and imported on ${ran.join(' and ')}${alone}; ${addonText}; the example's check: H9`)
