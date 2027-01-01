// The strict type check of the TypeScript trees (client DESIGN 5.6 gate 18; the server page's
// gate 15). Plain node 22; it runs TypeScript's `tsc`, found by tsc.mjs, and installs nothing.
//
//   node tools/typecheck.mjs                 check client/
//   node tools/typecheck.mjs client server   check each folder by its own tsconfig.json
//
// Each tsconfig.json is strict, refuses a name nobody uses, emits nothing, and allows only syntax
// Node's type stripping can erase, so the code that passes is the code Node runs. A folder's
// wrong.ts holds lines that must not compile, each with the words its message must hold (types/).
//
// It ends `ok typecheck: ...` when every folder passes, and `FAILED typecheck` otherwise,
// also when tsc or Node's types are not found: a check that cannot run never passes.
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { compiler } from './tsc.mjs'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const fail = (why) => { console.log(`FAILED typecheck: ${why}`); process.exit(1) }
const tsc = compiler(fail)

const dirs = process.argv.slice(2).length ? process.argv.slice(2) : ['client']
let lines = 0
for (const d of dirs) {
  const config = path.join(root, d, 'tsconfig.json')
  if (!fs.existsSync(config)) fail(`no ${path.relative(root, config)}`)
  const { errors, wrong } = tsc.check(config)
  if (errors.length > 0) { console.log(errors.join('\n')); fail(`${d}/ does not pass`) }
  lines += wrong
}
console.log(`ok typecheck: ${dirs.join(', ')} with ${tsc.version}${lines > 0 ? `; ${lines} wrong lines refused, each in its words` : ''}`)
