// A run's log (cli/DESIGN.md 2.6) as a file: what a line holds, and what a full one does.
import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { openLog } from '../logs.ts'

test('a line holds when, who and what, and a full log makes way for a new one', (t) => {
  const d = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-cli-'))
  t.after(() => { fs.rmSync(d, { recursive: true, force: true }) })
  const lines = (f: string): string[] => fs.readFileSync(path.join(d, f), 'utf8').split('\n').slice(0, -1).map((l) => l.replace(/^\d{4}-\d\d-\d\dT[\d:.]+Z\t/, ''))
  const log = openLog(d, 100)
  log('1', 'a\tb')
  log('ready', 'in 1 s')
  assert.deepEqual(lines('log'), ['1\ta\tb', 'ready\tin 1 s'])
  log('1', 'x'.repeat(60))
  assert.deepEqual(lines('log.1'), ['1\ta\tb', 'ready\tin 1 s'])
  assert.deepEqual(lines('log'), [`1\t${'x'.repeat(60)}`])
  openLog(d, 100)('1', 'y')
  assert.equal(lines('log').length, 1, 'the next start counts what is there')
  assert.deepEqual(lines('log.1'), [`1\t${'x'.repeat(60)}`])
})
