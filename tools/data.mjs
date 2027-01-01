#!/usr/bin/env node
// Puts `data` 5 where fero's TypeScript finds it before data 5 is on npm (client DESIGN 2.9).
// Run: node tools/data.mjs            check the checkout, build it, link it, check the link
//      node tools/data.mjs --check    check only: the link, the checkout at the pin, its build
//      node tools/data.mjs --get      where there is no checkout yet, clone one at the pin first
//
// The build is checked by `data`'s build id (BUILD_ID, `data-contract.1`), since dist/ is not
// tracked and so a dist/ built at another commit would pass every other check: the checkout's
// sources must give the id its contract/build.ts holds (data's own `contract/build-id.mjs
// --check`), the built dist/contract/build.js must hold that same id, and `data` imported
// through the link, in a fresh Node process, must load and export that id (so a module missing
// from dist/, or an entry that does not load, fails). A hand edit inside dist/ that still loads
// is not caught: that needs `data`'s build to write a list of its files' hashes
// (spec/SURFACE.md 7.2 item 32).
//
// The checkout is DATA_DIR, or `data` next to this repo. It must be a clean git checkout of
// pemrouz/data at PIN, below. The tool runs data's own build (`node build.mjs`, which writes the
// type-stripped package into its dist/), then links `node_modules/data` at this repo's root to
// the checkout, so `import ... from 'data'` resolves through data's package.json `exports` into
// dist/ and its shipped types, as it will from npm. node_modules is gitignored, and the walls
// forbid links only inside server/ and client/.
//
// It ends `ok data: <pin> linked at node_modules/data` or `FAIL data: <why>`.
import fs from 'node:fs'
import path from 'node:path'
import { execFileSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'

/** The data-5 commit fero's TypeScript is built and tested against. Moved only on purpose, in its own commit. */
export const PIN = '466e77b005c761e785880b11543319cb23089d6c'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const dir = path.resolve(process.env.DATA_DIR ?? path.join(root, '..', 'data'))
const link = path.join(root, 'node_modules', 'data')
const checkOnly = process.argv.includes('--check')

const fail = (why) => {
  console.log(`FAIL data: ${why}`)
  process.exit(1)
}
const git = (...args) => execFileSync('git', ['-C', dir, ...args], { encoding: 'utf8' }).trim()

if (!fs.existsSync(path.join(dir, '.git'))) {
  if (!process.argv.includes('--get')) fail(`no git checkout of data at ${dir}: run it with --get, or set DATA_DIR`)
  execFileSync('git', ['clone', '-q', 'https://github.com/pemrouz/data', dir], { stdio: 'inherit' })
  git('checkout', '-q', PIN)
}
let head = ''
try { head = git('rev-parse', 'HEAD') } catch { fail(`git cannot read the checkout at ${dir}`) }
if (head !== PIN) fail(`the checkout is at ${head.slice(0, 12)}, not the pin ${PIN.slice(0, 12)}: check out the pin`)
// Clean: no tracked change and no file git would add (dist/ is ignored by data's .gitignore).
if (git('status', '--porcelain') !== '') fail(`the checkout at ${dir} has changes: the pin's files must be as committed`)
let pkg
try { pkg = JSON.parse(fs.readFileSync(path.join(dir, 'package.json'), 'utf8')) } catch { fail('no package.json in the checkout') }
if (pkg.name !== 'data') fail(`the checkout's package is ${pkg.name}, not data`)

if (!checkOnly) {
  try {
    execFileSync(process.execPath, ['build.mjs'], { cwd: dir, stdio: ['ignore', 'ignore', 'pipe'] })
  } catch (e) {
    fail(`data's build failed: ${String(e.stderr ?? e.message).split('\n').filter(Boolean).slice(-3).join(' / ')}`)
  }
  fs.mkdirSync(path.dirname(link), { recursive: true })
  let had = null
  try { had = fs.lstatSync(link) } catch { /* no link yet */ }
  if (had !== null) {
    if (!had.isSymbolicLink()) fail(`${path.relative(root, link)} is not a link: move it away by hand`)
    fs.unlinkSync(link)
  }
  fs.symlinkSync(dir, link, 'dir')
}

// The check, after a link is made or on its own.
let target = null
try { target = fs.realpathSync(link) } catch { fail('node_modules/data is missing: run node tools/data.mjs') }
if (target !== fs.realpathSync(dir)) fail(`node_modules/data points at ${target}, not the checkout at ${dir}`)
const entry = pkg.exports?.['.']?.import
if (typeof entry !== 'string') fail('data\'s package.json names no import entry for "."')
if (!fs.existsSync(path.join(dir, entry))) fail(`data's build is missing (${entry}): run node tools/data.mjs`)
// The build's id: the checkout's, and the same in dist/ (else dist/ was built at another commit).
try {
  execFileSync(process.execPath, [path.join('contract', 'build-id.mjs'), '--check'], { cwd: dir, stdio: ['ignore', 'ignore', 'pipe'] })
} catch (e) {
  fail(`the checkout's build id is not the one its sources give: ${String(e.stderr ?? e.message).split('\n').filter(Boolean).slice(-1)[0]}`)
}
const idIn = (file) => {
  let text = ''
  try { text = fs.readFileSync(path.join(dir, file), 'utf8') } catch { return null }
  return /export const BUILD_ID\b[^=]*= '(sha256:[0-9a-f]{64})'/.exec(text)?.[1] ?? null
}
const want = idIn(path.join('contract', 'build.ts'))
if (want === null) fail('the checkout\'s contract/build.ts holds no build id')
const built = idIn(path.join('dist', 'contract', 'build.js'))
if (built === null) fail('the build in dist/ holds no build id, so it was made at another commit: run node tools/data.mjs')
if (built !== want) fail(`the build in dist/ is ${built.slice(0, 19)}, not the checkout's ${want.slice(0, 19)}: run node tools/data.mjs`)
// `data` as fero's code imports it: through the link, from this repo's root, in a fresh process.
let loaded = ''
try {
  loaded = execFileSync(process.execPath, ['--input-type=module', '-e', "const m = await import('data'); process.stdout.write(String(m.BUILD_ID))"], { cwd: root, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim()
} catch (e) {
  fail(`import('data') through the link fails: ${String(e.stderr ?? e.message).split('\n').filter((l) => /Error|error/.test(l)).slice(0, 1)[0] ?? 'see node'}`)
}
if (loaded !== want) fail(`import('data') through the link gives the build id ${loaded.slice(0, 19)}, not the checkout's ${want.slice(0, 19)}: run node tools/data.mjs`)
console.log(`ok data: ${PIN.slice(0, 12)} linked at node_modules/data`)
