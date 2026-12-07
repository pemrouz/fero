// Gate 18's walls (client DESIGN 1 and 5.6): client/src and client/test keep them, and each
// planted break is caught, so the check cannot pass by reading nothing.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'
import { srcWalls, testWalls, sources, specifiers } from './walls.ts'

const here = path.dirname(fileURLToPath(import.meta.url))
const client = path.resolve(here, '..')
const root = path.resolve(client, '..')
const src = path.join(client, 'src')

test('client/src keeps its walls', () => {
  assert.ok(sources(src).includes('world.ts'), 'the check read no source')
  assert.deepEqual(srcWalls(src), [])
})

test('client/test imports nothing of server/, world/ or crates/', () => {
  assert.deepEqual(testWalls(here, root), [])
})

// A clean copy of client/src passes; each plant, one at a time, breaks a wall.
const PLANTS: Array<[string, string, string]> = [
  ['an import from server/', 'lens.ts', "import { x } from '../../server/line.ts'\n"],
  ['an import from world/', 'lens.ts', "import { x } from '../../world/run.ts'\n"],
  ['an import from crates/', 'lens.ts', "import x from '../../crates/wasm/pkg/sim.js'\n"],
  ['native code', 'lens.ts', "import x from './addon.node'\n"],
  ['an outside package', 'lens.ts', "import x from 'left-pad'\n"],
  ['data outside data.ts', 'lens.ts', "import { lane } from 'data'\n"],
  ['net outside world.ts', 'lens.ts', "import net from 'node:net'\n"],
  ['bare net outside world.ts', 'lens.ts', "import { connect } from 'net'\n"],
  ['a builtin outside world.ts', 'lens.ts', "import { readFileSync } from 'node:fs'\n"],
  ['a socket name', 'lens.ts', 'const s = new WebSocket(url)\n'],
  ['fetch', 'lens.ts', 'await fetch(url)\n'],
  ['a require', 'lens.ts', "const net = require('net')\n"],
  ['an import made at run time', 'lens.ts', 'const m = await import(name)\n'],
  ['an export from outside', 'lens.ts', "export { x } from '../../server/line.ts'\n"],
  ['a dynamic import from outside', 'lens.ts', "const m = await import('../../server/line.ts')\n"],
  ['WeakRef', 'link.ts', 'const r = new WeakRef(link)\n'],
  ['FinalizationRegistry', 'link.ts', 'const r = new FinalizationRegistry(() => {})\n'],
]

const copy = (): string => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'walls-'))
  fs.cpSync(src, dir, { recursive: true })
  fs.writeFileSync(path.join(dir, 'lens.ts'), "import { rule } from './rule.ts'\nexport const lens = rule\n")
  fs.writeFileSync(path.join(dir, 'link.ts'), '// WeakRef in a comment is no break\nexport const s = "WebSocket in a string is no break"\n')
  fs.writeFileSync(path.join(dir, 'data.ts'), "import { lane } from 'data'\nexport { lane }\n")
  return dir
}

test('a clean copy passes, with data.ts importing data', () => {
  const dir = copy()
  try { assert.deepEqual(srcWalls(dir), []) } finally { fs.rmSync(dir, { recursive: true, force: true }) }
})

for (const [name, file, line] of PLANTS) {
  test(`a planted break is caught: ${name}`, () => {
    const dir = copy()
    try {
      fs.appendFileSync(path.join(dir, file), line)
      assert.ok(srcWalls(dir).length > 0, `${name} passed the walls`)
    } finally { fs.rmSync(dir, { recursive: true, force: true }) }
  })
}

test('a test that imports server/ breaks the test wall', () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'walls-test-'))
  const fake = path.join(dir, 'client', 'test')
  fs.mkdirSync(fake, { recursive: true })
  try {
    fs.writeFileSync(path.join(fake, 'a.test.ts'), "import { x } from '../../server/line.ts'\n")
    assert.equal(testWalls(fake, dir).length, 1)
  } finally { fs.rmSync(dir, { recursive: true, force: true }) }
})

test('the specifier reader sees every form', () => {
  const { written, made } = specifiers([
    "import a from './a.ts'",
    "import type { B } from './b.ts'",
    "import './c.ts'",
    "export * from './d.ts'",
    "const e = await import('./e.ts')",
    "const f = require('./f.ts')",
    "const g = await import(name)",
    "// import h from './h.ts'",
  ].join('\n'))
  assert.deepEqual(written.sort(), ['./a.ts', './b.ts', './c.ts', './d.ts', './e.ts', './f.ts'])
  assert.equal(made, 1)
})

// The clock, the random source and the timers are the recorder page's lint (its R2). Until
// that tool is in the tree this test says so, rather than pass in silence.
test('the clock lint passes over client/src', t => {
  const lint = path.join(root, 'tools', 'clock-lint.mjs')
  if (!fs.existsSync(lint)) { t.skip('tools/clock-lint.mjs is not in the tree yet (spec/RECORDER.md, step R2)'); return }
  const r = spawnSync(process.execPath, [lint], { cwd: root, encoding: 'utf8' })
  assert.equal(r.status, 0, r.stdout + r.stderr)
  assert.match(r.stdout, /ok clock-lint/)
})
