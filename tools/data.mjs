#!/usr/bin/env node
// Puts `data` 5 where fero's TypeScript finds it before data 5 is on npm (client DESIGN 2.14 pick 2).
// Run: node tools/data.mjs            check the checkout, build it, link it, check the link
//      node tools/data.mjs --check    check only: the link, the checkout at the pin, its build
//
// The checkout is DATA_DIR, or `data` next to this repo. It must be a clean git checkout of
// pemrouz/data at PIN, below. The tool runs data's own build (`node build.mjs`, which writes the
// type-stripped package into its dist/), then links `node_modules/data` at this repo's root to
// the checkout, so `import ... from 'data'` resolves through data's package.json `exports` into
// dist/ and its shipped types, as it will from npm. node_modules is gitignored, and the walls
// forbid links only inside server/ and client/. Probe P2 keeps its own pin (probes/p2/README.md).
//
// It ends `ok data: <pin> linked at node_modules/data` or `FAIL data: <why>`.
import fs from 'node:fs'
import path from 'node:path'
import { execFileSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'

/** The data-5 commit fero's TypeScript is built and tested against. Moved only on purpose, in its own commit. */
export const PIN = '46610e4a742b0b003f3518cf824cd8e3959e680f'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const dir = path.resolve(process.env.DATA_DIR ?? path.join(root, '..', 'data'))
const link = path.join(root, 'node_modules', 'data')
const checkOnly = process.argv.includes('--check')

const fail = (why) => {
  console.log(`FAIL data: ${why}`)
  process.exit(1)
}
const git = (...args) => execFileSync('git', ['-C', dir, ...args], { encoding: 'utf8' }).trim()

if (!fs.existsSync(path.join(dir, '.git'))) fail(`no git checkout of data at ${dir}: set DATA_DIR`)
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
console.log(`ok data: ${PIN.slice(0, 12)} linked at node_modules/data`)
