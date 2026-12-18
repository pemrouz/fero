// Gate 15 reaches every sub-folder of server/ and world/: each folder's tsconfig.json takes
// every .ts file under it, and its test script every test file, so a page's planned folder
// (server/derive/, world/scen/) is type-checked and tested the day it holds a file.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..')
const json = (f: string): Record<string, unknown> => JSON.parse(fs.readFileSync(path.join(repo, f), 'utf8')) as Record<string, unknown>

test('the type check and the tests of server/ and world/ take their sub-folders too', () => {
  for (const dir of ['server', 'world']) {
    assert.deepEqual(json(`${dir}/tsconfig.json`).include, ['**/*.ts'], `${dir}/tsconfig.json`)
    const scripts = json(`${dir}/package.json`).scripts as Record<string, string>
    // The server's suite also has a time limit on each test file, so a hang in the addon test fails
    // its run and ends it (spec/SHELL.md 2.8, "H8's review fixes").
    const limit = dir === 'server' ? ' --test-timeout=300000' : ''
    assert.equal(scripts.test, `node --test${limit} --experimental-strip-types '**/*.test.ts'`, `${dir}/package.json`)
  }
})
