// The strict type check of the TypeScript trees (client DESIGN 5.6 gate 18; the server page's
// gate 15). Plain node 22; it runs TypeScript's `tsc`, which must be on the PATH, with Node's
// types (`@types/node`), and installs nothing.
//
//   node tools/typecheck.mjs                 check client/
//   node tools/typecheck.mjs client server   check each folder by its own tsconfig.json
//
// Node's types are looked for, in order, in $FERO_TYPES (a folder holding `node/`), the repo's
// node_modules/@types, and the @types folder of each global node_modules (`npm root -g`, and
// each NODE_PATH entry). Each tsconfig.json is strict, refuses a name nobody uses, emits nothing,
// and allows only syntax Node's type stripping can erase, so the code that passes is the code
// Node runs.
//
// It ends `ok typecheck: ...` when every folder passes, and `FAILED typecheck` otherwise,
// also when tsc or Node's types are not found: a check that cannot run never passes.
import fs from 'node:fs'
import path from 'node:path'
import { spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const fail = (why) => { console.log(`FAILED typecheck: ${why}`); process.exit(1) }

const run = (cmd, args) => spawnSync(cmd, args, { cwd: root, encoding: 'utf8', shell: process.platform === 'win32' })

const tsc = run('tsc', ['--version'])
if (tsc.status !== 0) fail('no tsc on the PATH (TypeScript 5.8 or later, for erasableSyntaxOnly)')

const roots = []
if (process.env.FERO_TYPES) roots.push(process.env.FERO_TYPES)
roots.push(path.join(root, 'node_modules', '@types'))
const npm = run('npm', ['root', '-g'])
if (npm.status === 0) roots.push(path.join(npm.stdout.trim(), '@types'))
for (const p of (process.env.NODE_PATH ?? '').split(path.delimiter)) if (p) roots.push(path.join(p, '@types'))
const types = roots.find(r => fs.existsSync(path.join(r, 'node', 'index.d.ts')))
if (types === undefined) fail(`no @types/node in ${roots.join(', ')}; set FERO_TYPES to a folder that holds node/`)

const dirs = process.argv.slice(2).length ? process.argv.slice(2) : ['client']
for (const d of dirs) {
  const config = path.join(root, d, 'tsconfig.json')
  if (!fs.existsSync(config)) fail(`no ${path.relative(root, config)}`)
  const r = run('tsc', ['-p', config, '--typeRoots', types])
  if (r.status !== 0) { console.log((r.stdout + r.stderr).trim()); fail(`${d}/ does not pass`) }
}
console.log(`ok typecheck: ${dirs.join(', ')} with ${tsc.stdout.trim()}`)
