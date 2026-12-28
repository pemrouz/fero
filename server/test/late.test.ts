// What a server's JavaScript does outside a step, over the addon (spec/SHELL.md 2.8): a handler
// that waits on something not fero's, a timer or a fetch, and a handle used after its server's
// stop, once with another server running. And a fault in a step a wake started, in a child
// process, since it ends the process. One server a process, so this file is its own.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { FeroError, fero, type ServerOpened } from '../index.ts'
import type { Ctx } from '../run.ts'
import { port, until } from './real.ts'

const PROJECT = 'late-test'
const LIMIT = { timeout: 60_000 }
const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-late-'))
type Server = Awaited<ReturnType<typeof fero.server>>
let server: Server | undefined
let link: Awaited<ReturnType<typeof fero.connect>> | undefined
after(() => {
  try { link?.close() } catch { /* none */ }
  try { server?.stop() } catch { /* none */ }
  fs.rmSync(scratch, { recursive: true, force: true })
})

const sleep = (ms: number): Promise<void> => new Promise((ok) => { setTimeout(ok, ms) })

/** A server of one host, on a dir of its own, with `name` open and led. */
const serving = async (name: string, more: Record<string, unknown> = {}): Promise<{ s: Server, host: string, h: ServerOpened }> => {
  const host = `127.0.0.1:${await port()}`
  const s = await fero.server({ project: PROJECT, hosts: [host], me: 0, dir: fs.mkdtempSync(path.join(scratch, 'd-')) })
  server = s
  const h = await fero(name, { server: true, ...more }) as ServerOpened
  await until('both groups led', () => s.health().groups.filter((g) => g.name === name && g.role === 'leads').length === 2)
  return { s, host, h }
}

test('a handle of a stopped server never touches the server that came after it', LIMIT, async () => {
  const first = await serving('orders')
  await first.h.set(['k'], 'mine')
  const data = first.h.data
  first.s.stop()
  const { s, h } = await serving('items')
  await h.set(['k'], 'theirs')
  const destroyed = (e: unknown): boolean => e instanceof FeroError && e.code === 'destroyed' && e.outcome === 'refused'
  assert.throws(() => first.h.data, destroyed, 'data')
  assert.throws(() => JSON.stringify(data), /no server runs/, 'data read before the stop')
  await assert.rejects(Promise.resolve(first.h.set(['k'], 2)), destroyed, 'a write')
  assert.equal(await first.h.destroy(), true)
  assert.equal(await first.h.destroy(), false)
  assert.equal(s.health().groups.filter((g) => g.name === 'items').length, 2, 'items is still open')
  assert.equal(typeof (await h.set(['k'], 3)).version, 'string')
  s.stop()
  assert.equal(await h.destroy(), true, 'with no server running')
})
