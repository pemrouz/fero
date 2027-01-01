// TypeScript's compiler as the tools use it: `typecheck.mjs`, a folder at a time, and `pack.mjs`,
// for the package's type files and a check of them installed. It is $TSC, or `tsc` on the PATH, with
// Node's types (`@types/node`), and installs nothing.
//
// Node's types are looked for, in order, in $FERO_TYPES (a folder holding `node/`), the repo's
// node_modules/@types, and the @types folder of each global node_modules (`npm root -g`, and
// each NODE_PATH entry). A check that cannot run never passes: with no `tsc`, or no types, `fail`.
import fs from 'node:fs'
import path from 'node:path'
import { spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const run = (cmd, args, cwd = root) => spawnSync(cmd, args, { cwd, encoding: 'utf8', shell: process.platform === 'win32' })

/** Finds `tsc` and Node's types, or calls `fail`. Gives its version, and `check`. */
export const compiler = (fail) => {
  const bin = process.env.TSC ?? 'tsc'
  const tsc = run(bin, ['--version'])
  if (tsc.status !== 0) fail('no TSC, and no tsc on the PATH (TypeScript 5.8 or later, for erasableSyntaxOnly)')
  const roots = []
  if (process.env.FERO_TYPES) roots.push(process.env.FERO_TYPES)
  roots.push(path.join(root, 'node_modules', '@types'))
  const npm = run('npm', ['root', '-g'])
  if (npm.status === 0) roots.push(path.join(npm.stdout.trim(), '@types'))
  for (const p of (process.env.NODE_PATH ?? '').split(path.delimiter)) if (p) roots.push(path.join(p, '@types'))
  const types = roots.find(r => fs.existsSync(path.join(r, 'node', 'index.d.ts')))
  if (types === undefined) fail(`no @types/node in ${roots.join(', ')}; set FERO_TYPES to a folder that holds node/`)
  return {
    version: tsc.stdout.trim(),
    /**
     * Runs the program of `config`, a tsconfig.json, from `cwd`, and gives its errors, one text
     * each, its place first. A `wrong.ts` beside the config holds lines that must be refused: they
     * are counted in `wrong`, and each that is not as its words say is an error.
     */
    check (config, cwd = root) {
      const r = run(bin, ['-p', config, '--typeRoots', types], cwd)
      // A message's first line names its place, and the lines below it are indented.
      const errors = (r.stdout + r.stderr).trim().split(/\n(?=\S)/).filter((e) => e !== '')
      const file = path.join(path.dirname(config), 'wrong.ts')
      if (!fs.existsSync(file)) return { errors: r.status !== 0 && errors.length === 0 ? [`tsc ended with ${r.status}`] : errors, wrong: 0 }
      return wrongLines(file, path.relative(cwd, file).split(path.sep).join('/'), errors)
    },
  }
}

/**
 * The mistakes a file of wrong lines holds (`types.1`; spec/TYPES.md): under each `// wrong: words`
 * the next line must be refused, and its message must hold the words. Gives how many there are, and
 * the errors but for theirs, with one for each that is not so.
 */
const wrongLines = (file, name, said) => {
  const lines = fs.readFileSync(file, 'utf8').split('\n')
  const errors = [...said]
  let wrong = 0
  lines.forEach((l, i) => {
    const words = /^\s*\/\/ wrong: (.+)$/.exec(l)?.[1]
    if (words === undefined) return
    wrong++
    const its = errors.filter((e) => e.startsWith(`${name}(${i + 2},`))
    for (const e of its) errors.splice(errors.indexOf(e), 1)
    if (its.length === 0) errors.push(`${name}:${i + 2} compiles: ${lines[i + 1].trim()}`)
    else if (!its.some((e) => e.includes(words))) errors.push(`${name}:${i + 2} is refused without the words "${words}":\n${its.join('\n')}`)
  })
  return { errors, wrong }
}
