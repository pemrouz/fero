// The marker's three forms, the switch, and RULE_OFF's two halves (client DESIGN 4.1).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'
import { rule, switchOff, switchAllOn, offHits } from '../src/rule.ts'
import { tsOff } from '../src/rule-env.ts'

test('on, each form runs its body', () => {
  switchAllOn()
  let ran = 0
  rule('test.block', () => { ran++ })
  assert.equal(ran, 1)
  assert.equal(rule('test.guard', () => false, true), false)
  assert.equal(rule('test.value', () => 2, 1), 2)
})

test('off, the body is skipped and the third argument stands in', () => {
  let ran = 0
  switchOff('test.block')
  rule('test.block', () => { ran++ })
  assert.equal(ran, 0)
  assert.equal(offHits(), 1)
  switchOff('test.guard')
  assert.equal(rule('test.guard', () => false, true), true)
  switchOff('test.value')
  assert.equal(rule('test.value', () => 2, 1), 1)
  assert.equal(rule('test.other', () => 3, 0), 3, 'another id stays on')
  assert.equal(offHits(), 1)
  switchAllOn()
  assert.equal(rule('test.value', () => 2, 1), 2)
})

test('RULE_OFF names the TypeScript half alone, both halves, or the Rust half alone', () => {
  assert.equal(tsOff(undefined), '')
  assert.equal(tsOff(''), '')
  assert.equal(tsOff('open.6'), 'open.6')
  assert.equal(tsOff('open.6:ts'), 'open.6')
  assert.equal(tsOff('open.6:rust'), '')
})

// rule-env.ts in a process of its own: it switches the rule off and leaves the hit file only
// when the marker was reached.
const env = fileURLToPath(new URL('../src/rule-env.ts', import.meta.url))
const ruleTs = fileURLToPath(new URL('../src/rule.ts', import.meta.url))
const run = (off: string, reach: boolean): { out: string, hit: boolean } => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'rule-env-'))
  const hit = path.join(dir, 'hit')
  const script = path.join(dir, 'probe.ts')
  fs.writeFileSync(script, `import { rule } from ${JSON.stringify(ruleTs)}\n${reach ? "console.log(rule('test.env', () => 'on', 'off'))" : "console.log('not reached')"}\n`)
  const r = spawnSync(process.execPath, ['--experimental-strip-types', '--no-warnings', '--import', env, script], {
    encoding: 'utf8', env: { ...process.env, RULE_OFF: off, RULE_HIT_FILE: hit },
  })
  const res = { out: r.stdout.trim(), hit: fs.existsSync(hit) }
  fs.rmSync(dir, { recursive: true, force: true })
  assert.equal(r.status, 0, r.stderr)
  return res
}

test('rule-env.ts switches the id off and marks the hit', () => {
  assert.deepEqual(run('test.env', true), { out: 'off', hit: true })
  assert.deepEqual(run('test.env:ts', true), { out: 'off', hit: true })
  assert.deepEqual(run('test.env:rust', true), { out: 'on', hit: false })
  assert.deepEqual(run('test.env', false), { out: 'not reached', hit: false })
})

test('an id is switched off whole, never as the start of a longer id', () => {
  switchOff('test.rule.1')
  assert.equal(rule('test.rule.14', () => 2, 1), 2, 'test.rule.14 went off with test.rule.1')
  assert.equal(rule('test.rule.1', () => 2, 1), 1)
  switchAllOn()
})
