// The ops at a real server over loopback (spec/SURFACE.md 5.6 picks 13 to 16): what the leader works
// out, from a client's write, a batch's item and a method's step, as the answers give it, and as
// a live link's rows and a get read it. One server a process, so this file of its own.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { FeroError, fero, op } from '../index.ts'
import { endAll, ownDir, port, until } from './real.ts'

const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-ops-'))
after(() => {
  endAll()
  fs.rmSync(scratch, { recursive: true, force: true })
})

/** The row `k` as JSON. */
const text = (v: unknown): string => JSON.stringify(v)
const code = (h: PromiseLike<unknown>): Promise<string> => Promise.resolve(h).then(() => 'done', (e: unknown) => (e instanceof FeroError ? e.code : String(e)))

test('op.now, op.push and a merge, alone, in a batch and in a method: the answers, the live rows and a get agree', { timeout: 60_000 }, async () => {
  const at = { project: 'ops', hosts: [`127.0.0.1:${await port()}`] }
  const posts = await fero('posts', { server: true, me: 0, dir: ownDir(scratch), ...at })
  const f = await fero('posts', { hosts: at.hosts }) as any
  let live: any = null
  f.data.connect((v: unknown) => { live = v })

  // On a row not there, a push sets its items whole; then each goes past the last.
  assert.equal((await f.set(['log'], op.push('a'))).value, 1)
  assert.equal((await f.set(['log'], op.push('b', { c: 1 }))).value, 3)
  await f.set(['p'], { title: 'one', tags: [] })
  assert.equal((await f.data.p.tags.set(op.push('x', 'y'))).value, 2)
  assert.equal(await code(f.data.p.title.set(op.push('z'))), 'conflict')
  assert.equal(await code(f.data.p.no.tags.set(op.push('z'))), 'absent-path')

  // The leader's time, near this machine's, and a Duration later.
  const before = Date.now()
  const seen = (await f.data.p.at.set(op.now())).value as number
  assert.ok(Number.isInteger(seen) && Math.abs(seen - before) < 10_000, `a time of ${seen}, not ${before}`)
  const later = (await f.data.p.until.set(op.now('1h'))).value as number
  assert.ok(later - seen >= 3_600_000 && later - seen < 3_610_000, 'an hour later')

  // One batch of a merge, a push and an add, each seeing the one before; and one refused leaves
  // nothing of its merge.
  const acks = await f.batch([
    { key: ['p'], value: op.merge({ title: 'two', votes: 1 }) },
    { key: ['p', 'tags'], value: op.push('z') },
    { key: ['p', 'votes'], value: op.incr(2) },
  ])
  assert.deepEqual(acks.map((a: { value: unknown }) => a.value), [undefined, 3, 3])
  assert.equal(await code(f.batch([{ key: ['p'], value: op.merge({ title: 'three' }) }, { key: ['p', 'title'], value: op.push(1) }])), 'conflict')

  const want = { title: 'two', tags: ['x', 'y', 'z'], at: seen, until: later, votes: 3 }
  await until('the live rows', () => text(live?.p) === text(want) && text(live?.log) === text(['a', 'b', { c: 1 }]))
  assert.deepEqual(await f.data.p.get(), want)
  await f.close()
  await posts.close()
})

test('a method\'s step takes them, and reads what they made', { timeout: 60_000 }, async () => {
  const at = { project: 'ops', hosts: [`127.0.0.1:${await port()}`] }
  const posts = await fero('threads', {
    server: true, me: 0, dir: ownDir(scratch), ...at,
    methods: {
      open: (id: string, ctx: any) => ctx.data[id].set({ replies: [] }),
      reply: { at: 'row', run: async (body: string, ctx: any) => {
        const { value: count } = await ctx.at.replies.set(op.push({ body }))
        await ctx.at.last.set(op.now())
        return { count, row: await ctx.at.get() }
      } },
    },
  } as any)
  const f = await fero('threads', { hosts: at.hosts }) as any
  await f.data.open('t')
  for (const n of [1, 2]) {
    const { count, row } = await f.data.t.reply(`body ${n}`)
    assert.equal(count, n)
    assert.deepEqual([row.replies.at(-1), row.replies.length, typeof row.last], [{ body: `body ${n}` }, n, 'number'])
  }
  await f.close()
  await posts.close()
})
