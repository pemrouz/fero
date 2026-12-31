// A web page as a client of a real server (spec/BROWSER.md 4 and 6), run here by Node's own
// `WebSocket` in a process that loads what a page loads, `client/src/web.ts`: it finds its server by
// the address book, reads live, writes and calls; it goes on when its server is killed; it ends its
// session as it goes; and it says which project it means. A page of another site is refused at the
// link (crates/io/tests/ws.rs), and examples/15-page is for a real browser.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import { spawn, type ChildProcess } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { pathToFileURL } from 'node:url'
import { fero } from '../index.ts'
import { endAll, ownDir, port, until } from './real.ts'

const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-page-'))
after(() => { endAll(); fs.rmSync(scratch, { recursive: true, force: true }) })

const WEB = JSON.stringify(pathToFileURL(path.join(import.meta.dirname, '..', '..', 'client', 'src', 'web.ts')).href)
const SERVER = JSON.stringify(pathToFileURL(path.join(import.meta.dirname, '..', 'index.ts')).href)

/** What a page has and Node does not: a life of its own, and a window's events, which `leave` fires. */
const WINDOW = `
setInterval(() => {}, 1000)
const window = new EventTarget()
globalThis.addEventListener = window.addEventListener.bind(window)
const leave = (persisted) => { window.dispatchEvent(Object.assign(new Event('pagehide'), { persisted })) }
const said = (x) => { console.log(JSON.stringify(x)) }
`

/** A page that runs `code`, with what it says line by line. */
const page = (code: string): { kid: ChildProcess, said: unknown[], exited: Promise<number | null> } => {
  const file = path.join(fs.mkdtempSync(path.join(scratch, 'p-')), 'page.mjs')
  fs.writeFileSync(file, `${WINDOW}const { fero, op, FeroError } = await import(${WEB})\n${code}`)
  const kid = spawn(process.execPath, ['--no-warnings', '--experimental-strip-types', file], { stdio: ['ignore', 'pipe', 'inherit'] })
  const said: unknown[] = []
  let rest = ''
  kid.stdout!.setEncoding('utf8').on('data', (t: string) => {
    const lines = (rest + t).split('\n')
    rest = lines.pop()!
    said.push(...lines.map((l) => JSON.parse(l) as unknown))
  })
  return { kid, said, exited: new Promise((ok) => { kid.once('exit', ok) }) }
}

test('a page reads live, writes, calls, and ends its session as it goes', { timeout: 60_000 }, async () => {
  const host = `127.0.0.1:${await port()}`
  const book = `127.0.0.1:${await port()}`
  const at = { project: 'page-test', hosts: [host], me: 0, dir: ownDir(scratch), rendezvous: book }
  await fero('likes', { server: true, ...at, methods: {
    like: { at: 'row', async run(n: number, ctx: any) { ctx.at.set({ count: ((await ctx.at.get())?.count ?? 0) + n }) } },
  } })
  const words = await fero('words', { server: true, ...at })
  await fero('here', { server: true, ...at })
  let rows: string[] = []
  const watch = await fero('here', { hosts: host, project: 'page-test' })
  ;(watch as { data: { connect: (fn: (now: object) => void) => void } }).data.connect((now) => { rows = Object.keys(now) })
  await words.set(['post'], { a: 1 })

  const p = page(`
    const at = { project: 'page-test', rendezvous: ${JSON.stringify(book)} }
    const likes = await fero('likes', at)
    likes.data.post.count.connect((n) => { said(['count', n]) })
    const words = await fero('words', at)
    await words.data.post.b.set(2)
    await words.data.post.a.set(op.incr(1))
    await likes.data.post.like(5)
    const here = await fero('here', at)
    await here.set(['tab'], 1, { while: 'session' })
    said(['in', await words.data.post.get()])
    leave(true)
    setTimeout(() => { said(['still in']); setTimeout(() => leave(false), 300) }, 300)
  `)
  try {
    await until('the page is in', () => p.said.some((s) => (s as unknown[])[0] === 'in'))
    assert.deepEqual(p.said.find((s) => (s as unknown[])[0] === 'in'), ['in', { a: 2, b: 2 }])
    await until('its row', () => rows.includes('tab'))
    await until('the call, live', () => JSON.stringify(p.said).includes('["count",5]'))
    await until('a page the browser may bring back stays', () => JSON.stringify(p.said).includes('still in'))
    assert.deepEqual(rows, ['tab'])
    await until('the row goes with the page', () => rows.length === 0, 2_000)
  } finally {
    p.kid.kill('SIGKILL')
  }
})

test('a page goes on when the server it dialled is killed and comes back', { timeout: 60_000 }, async () => {
  const host = `127.0.0.1:${await port()}`
  const dir = ownDir(scratch)
  const serve = (): ChildProcess => {
    const file = path.join(scratch, 'server.mjs')
    fs.writeFileSync(file, `const { fero } = await import(${SERVER})\nawait fero('n', { server: true, project: 'page-back', hosts: [${JSON.stringify(host)}], me: 0, dir: ${JSON.stringify(dir)} })\n`)
    return spawn(process.execPath, ['--no-warnings', '--experimental-strip-types', file], { stdio: ['ignore', 'ignore', 'inherit'] })
  }
  let server = serve()
  const p = page(`
    const n = await fero('n', { project: 'page-back', hosts: ${JSON.stringify(host)} })
    for (let k = 1; ; k++) {
      await n.set(['k'], k, { retry: true }).catch(() => {})
      said(k)
      await new Promise((ok) => setTimeout(ok, 20))
    }
  `)
  try {
    await until('the first writes', () => p.said.length >= 3)
    server.kill('SIGKILL')
    await new Promise((ok) => server.once('exit', ok))
    const at = p.said.length
    server = serve()
    await until('writes after the kill', () => p.said.length >= at + 5)
  } finally {
    p.kid.kill('SIGKILL')
    server.kill('SIGKILL')
  }
})

test('a page names its project, one for all it opens', { timeout: 30_000 }, async () => {
  const p = page(`
    const why = (p) => p.then(() => 'open', (e) => [e instanceof FeroError, e.code, e.message + e.hint])
    said(await why(fero('a')))
    said(await why(fero('a', { hosts: '127.0.0.1:1' })))
    void fero('a', { project: 'one', hosts: '127.0.0.1:1' }).catch(() => {})
    said(await why(fero('b', { project: 'two', hosts: '127.0.0.1:1' })))
    process.exit(0)
  `)
  assert.equal(await p.exited, 0)
  const [none, noProject, two] = p.said as [boolean, string, string][]
  for (const w of [none, noProject, two]) assert.deepEqual(w!.slice(0, 2), [true, 'config'])
  assert.match(none![2], /project: 'shop'/)
  assert.match(noProject![2], /project: 'shop'/)
  assert.match(two![2], /"two".*"one"/)
})
