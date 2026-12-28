// TEST-08's viewer on a real run with a resource that keeps no rows (spec/SURFACE.md 5.18): one
// server in this process, a client that writes to the resource, then another that connects to it,
// whose picture has no row. Then `io`'s example `trace` and the viewer's check in its real mode.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { port } from '../../server/test/real.ts'
import { fero, type Opened } from '../../server/index.ts'
import { readReal } from '../trace.ts'
import { checkTrace } from '../view.ts'
import { ROOT } from '../wasm.ts'

test('TEST-08 on a real run: a picture of a resource with rows: false holds no row, and the check takes it', { skip: process.platform !== 'linux' && 'Linux only' }, async (t) => {
  const at = mkdtempSync(path.join(os.tmpdir(), 'fero-real-stream-'))
  t.after(() => { rmSync(at, { recursive: true, force: true }) })
  const dir = path.join(at, 's0'), views = path.join(at, 'views')
  mkdirSync(dir)
  const hosts = [`127.0.0.1:${await port()}`]
  const server = await fero.server({ project: 'view', hosts, me: 0, dir })
  await fero('visits', { server: true, rows: false })
  const writer = await fero.connect('view')
  await (await fero('visits', { hosts, server: false }) as Opened).set(['v0'], { page: 'home' })
  writer.close()
  const reader = await fero.connect('view')
  const visits = await fero('visits', { hosts, server: false }) as Opened
  const live = (visits.data as { connect(): { ready: Promise<unknown>, value: object } }).connect()
  await live.ready
  assert.deepEqual(Object.keys(live.value), [], 'the picture has no row')
  reader.close()
  server.stop()
  const built = spawnSync('cargo', ['run', '-q', '--release', '-p', 'io', '--example', 'trace', '--', '--out', views, dir], { cwd: ROOT, encoding: 'utf8' })
  assert.equal(built.status, 0, built.stdout + built.stderr)
  assert.equal(checkTrace(readReal(views)).red, null)
})
