// Reading the past on a real server (spec/PAST.md, test P4): a child process that is killed and
// started again over its folder, so what is read comes from the log on its disk as well as from
// memory. A row, a field, a room and a row of one, at the version of each write made before the
// kill and after it, against a plain history kept here as the writes were answered.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fero, type Spawned } from '../index.ts'
import { draws } from '../../client/test/script.ts'
import { endAll, ownDir, port, until } from './real.ts'

const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-past-'))
after(() => { endAll(); fs.rmSync(scratch, { recursive: true, force: true }) })

const SERVER = path.join(scratch, 'server.ts')
fs.writeFileSync(SERVER, `import { fero } from ${JSON.stringify(path.join(import.meta.dirname, '..', 'index.ts'))}
const [dir, host] = process.argv.slice(2)
const at = { server: true, project: 'past-test', hosts: [host], me: 0, dir }
await fero('stock', at)
await fero('chat', { ...at, rows: 'grouped' })
console.log('up')
`)

type Any = any
/** A lens's commits as their writes were answered: each one's version, and what was there after it. */
type History = { version: string, value: Any }[]

test('a past of a row, a field, a room and a row of one holds what each write left, the writes of before a kill too; its steps and its walk are the history', { timeout: 120_000 }, async () => {
  const host = `127.0.0.1:${await port()}`, dir = ownDir(scratch)
  const start = (): Spawned => fero.spawn(SERVER, [dir, host])
  let server = start()
  await until('the server', () => server.out.includes('up'))
  try {
    const at = { project: 'past-test', hosts: [host] }
    const stock = await fero('stock', at) as Any, chat = await fero('chat', { ...at, rows: 'grouped' }) as Any
    const draw = draws(7)
    const rows = new Map<string, { at: string[], all: History }>()
    const room = new Map<string, History>()
    const value = (h: History | undefined): Any => h?.at(-1)?.value
    /** One write, and what it left, by the plain rule. */
    const write = async (n: number): Promise<void> => {
      const grouped = draw(2) === 0
      const keys = grouped ? [`r${draw(2)}`, `m${draw(3)}`] : [`k${draw(3)}`]
      const name = keys.join('/')
      const f = grouped ? chat : stock
      const h = rows.get(name) ?? rows.set(name, { at: keys, all: [] }).get(name)!
      const now = value(h.all)
      const kind = now === undefined ? 0 : draw(6)
      const next = kind < 2 ? { n, tag: `t${n}` } : kind < 5 ? { ...now, n } : undefined
      const row = f.at(...keys)
      const ack = kind < 2 ? await row.set(next) : kind < 5 ? await row.n.set(n) : await row.remove()
      h.all.push({ version: ack.version, value: next })
      if (!grouped) return
      const was = room.get(keys[0]!) ?? room.set(keys[0]!, []).get(keys[0]!)!
      const left = { ...value(was), [keys[1]!]: next }
      if (next === undefined) delete left[keys[1]!]
      was.push({ version: ack.version, value: Object.keys(left).length === 0 ? undefined : left })
    }
    const plain = (v: unknown): unknown => (v === undefined ? undefined : JSON.parse(JSON.stringify(v)))
    /** A lens's past at each commit of `all`, one drawn from them, and from there to now. */
    const check = async (lens: Any, all: History, of: (v: Any) => unknown, what: string): Promise<void> => {
      const i = draw(all.length)
      const was = await lens.past(all[i]!.version, { to: 'latest' })
      assert.deepEqual([was.version, plain(was.value)], [all[i]!.version, of(all[i]!.value)], `${what} at ${i} of ${all.length}`)
      assert.deepEqual([...was].map(([v, c]: [unknown, Any]) => [c.version, plain(v)]), all.slice(i).map((x) => [x.version, of(x.value)]), `${what} from ${i}`)
      if (i > 0) assert.deepEqual(plain(was.step(-1).value), of(all[i - 1]!.value), `${what} before ${i}`)
      assert.deepEqual(plain((await lens.past(was.step(all.length - 1 - i).cursor)).value), plain(await lens.get()), `${what}: now`)
      const back = Math.min(all.length, 1 + draw(4))
      assert.deepEqual(plain((await lens.past(-back)).value), of(all[all.length - back - 1]?.value), `${what}: ${-back}`)
    }
    const checkAll = async (when: string): Promise<void> => {
      for (const [name, { at: keys, all }] of rows) {
        const f = keys.length === 2 ? chat : stock
        await check(f.at(...keys), all, (v) => v, `${when}, ${name}`)
        const i = draw(all.length)
        assert.deepEqual(await f.at(...keys, 'tag').past(all[i]!.version).then((p: Any) => p.value), all[i]!.value?.tag, `${when}, ${name}'s field`)
      }
      for (const [name, all] of room) await check(chat.at(name), all, (v) => v, `${when}, room ${name}`)
    }
    for (let n = 0; n < 150; n++) await write(n)
    await checkAll('first')
    const noon = new Date()
    const then = new Map([...rows].map(([k, h]) => [k, value(h.all)]))
    await new Promise((ok) => { setTimeout(ok, 20) })
    server.child.kill('SIGKILL')
    await server.exited
    server = start()
    await until('the server again', () => server.out.includes('up'))
    await checkAll('after a kill')
    for (let n = 150; n < 250; n++) await write(n)
    await checkAll('with more written')
    for (const [name, { at: keys }] of rows) if (then.has(name)) assert.deepEqual((await (keys.length === 2 ? chat : stock).at(...keys).past(noon)).value, then.get(name), `${name} at a time`)
    // A remove of a row never written is told a version no commit holds: the past there is from before them all.
    const nothing = await stock.data.never.remove()
    await stock.data.never.set({ n: 1 })
    const before = await stock.data.never.past(nothing.version, { to: 'latest' })
    assert.deepEqual([before.value, before.version, [...before].map(([v]: [unknown]) => plain(v))], [undefined, undefined, [{ n: 1 }]])
    await stock.close()
    await chat.close()
  } finally {
    await server.stop()
  }
})
