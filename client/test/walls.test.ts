// Gate 18's walls (client DESIGN 1 and 5.6): client/src and client/test keep them, and each
// planted break is caught, so the check cannot pass by reading nothing.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'
import { ownerWall, srcWalls, testWalls, sources, specifiers } from './walls.ts'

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
  // Roads around the walls a first review found; each must be caught.
  ['an import inside a template', 'link.ts', 'export const t = `${(await import("node:net")).connect}`\n'],
  ['a socket inside a template', 'link.ts', 'export const t = `${new WebSocket(url)}`\n'],
  ['WeakRef inside a template', 'link.ts', 'export const t = `${new WeakRef(link)}`\n'],
  ['fetch called as fetch?.()', 'lens.ts', 'await fetch?.(url)\n'],
  ['fetch taken as a value', 'lens.ts', 'const f = fetch\n'],
  ['a builtin by getBuiltinModule', 'lens.ts', "const net = process.getBuiltinModule('node:net')\n"],
  ['a module by createRequire', 'lens.ts', 'const r = createRequire(import.meta.url)\n'],
  ['process.binding', 'lens.ts', "const b = process.binding('tcp_wrap')\n"],
  ['a path with backslashes', 'lens.ts', "import { x } from './..\\\\..\\\\server/line.ts'\n"],
  ['a path with a percent sign', 'lens.ts', "import { x } from './%2e%2e/%2e%2e/server/line.ts'\n"],
  ['a string-named import from outside', 'lens.ts', "import { \"x\" as x } from '../../server/line.ts'\n"],
  ['a string-named export from outside', 'lens.ts', "export { \"x\" } from '../../server/line.ts'\n"],
  ['an import from a file: URL', 'lens.ts', "import { x } from 'file:///srv/server/line.ts'\n"],
  ['an import from the root', 'lens.ts', "import { x } from '/srv/server/line.ts'\n"],
  ['an import whose path is a template', 'lens.ts', 'const m = await import(`../../server/line.ts`)\n'],
  ['a .cjs file', 'sock.cjs', "module.exports = 1\n"],
  ['a .js file', 'sock.js', 'export const x = 1\n'],
  ['fetch after a dot', 'lens.ts', 'await globalThis.fetch(url)\n'],
  ['fetch after ?.', 'lens.ts', 'await globalThis?.fetch(url)\n'],
  ['fetch on self', 'lens.ts', 'await self.fetch(url)\n'],
  ['a socket named as a string', 'lens.ts', "const S = (globalThis as any)['WebSocket']\n"],
  ['fetch named as a string', 'lens.ts', "const f = (globalThis as any)[\"fetch\"]\n"],
  ['a loader named as a string', 'lens.ts', "const net = (process as any)['getBuiltinModule']('node:net')\n"],
  ['process.binding named as a string', 'lens.ts', "const b = (process as any)['binding']('tcp_wrap')\n"],
  ['a tab in an import path', 'lens.ts', "import { x } from './.\t./.\t./server/line.ts'\n"],
  ['a space in an import path', 'lens.ts', "import { x } from './ ../server/line.ts'\n"],
  ['the owner setter outside owner.ts', 'lens.ts', "import { answerForTests } from './owner.ts'\nanswerForTests({ callDeadline: 'unknown' })\n"],
  ['the owner setter named as a string', 'lens.ts', "import * as o from './owner.ts'\n(o as any)['answerForTests']({ attemptText: 'call-id' })\n"],
  // Roads to the owner setter a second review found; each must be caught.
  ['owner.ts taken whole, the name built', 'lens.ts', "import * as o from './owner.ts'\n;(o as any)['answer' + 'ForTests']({ callDeadline: 'unknown' })\n"],
  ['owner.ts taken whole, its values walked', 'lens.ts', "import * as o from './owner.ts'\nfor (const f of Object.values(o)) if (typeof f === 'function') (f as any)({ callDeadline: 'unknown' })\n"],
  ['owner.ts exported whole', 'index.ts', "export * from './owner.ts'\n"],
  ['owner.ts exported whole as a name', 'index.ts', "export * as o from './owner.ts'\n"],
  ['owner.ts taken whole beside a default', 'lens.ts', "import d, * as o from './owner.ts'\n"],
  ['owner.ts taken whole from a folder below', 'codec/num.ts', "import * as o from '../owner.ts'\n"],
  ['the owner setter as a template', 'lens.ts', "import { callDeadline } from './owner.ts'\nconst k = `answerForTests`\n"],
  ['the owner setter escaped in a string', 'lens.ts', "const k = 'answer\\u0046orTests'\n"],
  ['the owner setter escaped by \\x', 'lens.ts', "const k = \"answer\\x46orTests\"\n"],
  ['the owner setter escaped by \\u{}', 'lens.ts', "const k = 'answer\\u{46}orTests'\n"],
  ['owner.ts by import()', 'lens.ts', "const o: any = await import('./owner.ts')\n;o['answer' + 'ForTests']({})\n"],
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

test('a link inside client/src is a break, since the walls do not follow it', () => {
  const dir = copy()
  try {
    fs.symlinkSync(path.join(root, 'server'), path.join(dir, 'more'))
    assert.ok(srcWalls(dir).some(b => b.file === 'more'), 'a link passed the walls')
  } finally { fs.rmSync(dir, { recursive: true, force: true }) }
})

test('a node_modules folder inside client/src is read, as every folder is', () => {
  const dir = copy()
  try {
    fs.mkdirSync(path.join(dir, 'node_modules'))
    fs.writeFileSync(path.join(dir, 'node_modules', 'x.ts'), "import net from 'node:net'\n")
    const breaks = srcWalls(dir)
    assert.ok(breaks.some(b => b.file === path.join('node_modules', 'x.ts')), 'a file in node_modules passed the walls')
  } finally { fs.rmSync(dir, { recursive: true, force: true }) }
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

test('server/\'s product code never names the owner setter, nor takes client/src/owner.ts whole', () => {
  const server = path.join(root, 'server')
  assert.ok(sources(server).some((f) => !f.includes('test')), 'the check read no product source of server/')
  assert.deepEqual(ownerWall(server, path.join(src, 'owner.ts'), true), [])
})

// The server's check, on a fake tree: a clean product file passes, a test may answer the
// questions, and each plant in product code is caught.
const SERVER_PLANTS: Array<[string, string]> = [
  ['the setter by name', "import { answerForTests } from '../client/src/owner.ts'\n"],
  ['owner.ts taken whole', "import * as o from '../client/src/owner.ts'\n"],
  ['owner.ts exported whole', "export * from '../client/src/owner.ts'\n"],
  ['owner.ts by import()', "const o = await import('../client/src/owner.ts')\n"],
  ['the setter escaped', "const k = 'answer\\u0046orTests'\n"],
]

for (const [name, line] of SERVER_PLANTS) {
  test(`a planted break of server/'s owner wall is caught: ${name}`, () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'walls-server-'))
    const server = path.join(dir, 'server')
    const owner = path.join(dir, 'client', 'src', 'owner.ts')
    fs.mkdirSync(path.join(server, 'test'), { recursive: true })
    fs.mkdirSync(path.dirname(owner), { recursive: true })
    try {
      fs.writeFileSync(owner, 'export const answerForTests = (): void => {}\n')
      fs.writeFileSync(path.join(server, 'line.ts'), "import { callDeadline } from '../client/src/owner.ts'\nexport const x = callDeadline\n")
      fs.writeFileSync(path.join(server, 'test', 'line.test.ts'), "import { answerForTests } from '../../client/src/owner.ts'\nanswerForTests()\n")
      assert.deepEqual(ownerWall(server, owner, true), [], 'the clean tree broke the wall')
      fs.appendFileSync(path.join(server, 'line.ts'), line)
      assert.ok(ownerWall(server, owner, true).length > 0, `${name} passed server/'s owner wall`)
    } finally { fs.rmSync(dir, { recursive: true, force: true }) }
  })
}

const TEST_PLANTS: Array<[string, string]> = [
  ['an import from server/', "import { x } from '../../server/line.ts'\n"],
  ['a string-named import from crates/', "import { \"x\" as x } from '../../crates/wasm/pkg/sim.js'\n"],
  ['an import whose path is made at run time', "const m = await import(new URL('../../server/line.ts', import.meta.url).href)\n"],
  ['a module by createRequire', "const r = createRequire(import.meta.url)\n"],
  ['an import from the root', "import { x } from '/srv/server/line.ts'\n"],
  ['a path with backslashes', "import { x } from '..\\\\..\\\\server/line.ts'\n"],
  ['native code', "import x from './addon.node'\n"],
  ['a tab in an import path', "import { x } from '.\t./.\t./server/line.ts'\n"],
  ['a loader named as a string', "const r = (m as any)['createRequire'](import.meta.url)\n"],
]

for (const [name, line] of TEST_PLANTS) {
  test(`a planted break of the test wall is caught: ${name}`, () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'walls-test-'))
    const fake = path.join(dir, 'client', 'test')
    fs.mkdirSync(fake, { recursive: true })
    try {
      fs.writeFileSync(path.join(fake, 'clean.test.ts'), "import { test } from 'node:test'\nimport { hex } from './bytes.ts'\nconst g = new URL('../../crates/wire/golden/', import.meta.url)\n")
      assert.deepEqual(testWalls(fake, dir), [], 'the clean test file broke the wall')
      fs.writeFileSync(path.join(fake, 'a.test.ts'), line)
      assert.ok(testWalls(fake, dir).length > 0, `${name} passed the test wall`)
    } finally { fs.rmSync(dir, { recursive: true, force: true }) }
  })
}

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
    "import { \"i\" as i } from './i.ts'",
    "export { \"j\" } from './j.ts'",
    "const k = Array.from('./not-a-path.ts')",
    "const l = `${await import('./l.ts')}`",
  ].join('\n'))
  assert.deepEqual(written.sort(), ['./a.ts', './b.ts', './c.ts', './d.ts', './e.ts', './f.ts', './i.ts', './j.ts', './l.ts'])
  assert.equal(made, 1)
})

// The clock, the random source and the timers are the recorder page's lint (its R2), run here
// as gate 18 says; a tree without it fails.
test('the clock lint passes over client/src', () => {
  const lint = path.join(root, 'tools', 'clock-lint.mjs')
  assert.ok(fs.existsSync(lint), 'tools/clock-lint.mjs is not in the tree')
  const r = spawnSync(process.execPath, [lint], { cwd: root, encoding: 'utf8' })
  assert.equal(r.status, 0, r.stdout + r.stderr)
  assert.match(r.stdout, /ok clock-lint/)
})
