// The calls of real servers' lives (debug/DESIGN.md 5 bar 2): three servers under load, one killed.
// Each call that ran on any of them is cut out of its server's recording alone, as it is cut out of
// what a replay of the whole life by `io`'s example `trace` gives; and it does the same again alone,
// and again from a saved file in a process of its own.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import { type ChildProcess, spawn, spawnSync } from 'node:child_process'
import { once } from 'node:events'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { isDeepStrictEqual } from 'node:util'
import { Reader, Writer } from '../../client/src/codec/num.ts'
import { KIND } from '../../server/calls.ts'
import { fero } from '../../server/index.ts'
import { endAll, port, release, repo } from '../../server/test/real.ts'
import { lineOf } from '../../world/calls.ts'
import { type App, appIn } from '../app.ts'
import { again } from '../again.ts'
import { type Cut, type LineCall, type Turn, cut, someCheck } from '../cut.ts'
import { FILE_HEAD } from '../disk.ts'
import { eventsOf, eventsSince } from '../events.ts'
import { GAVE, SAID, callOf, fileOf, lineCalls } from '../front.ts'
import { alone } from '../host.ts'
import type { Host } from '../play.ts'
import { type Line, keyOf } from '../log.ts'
import { questionsOf } from '../questions.ts'
import { plain, runs, save, textOf } from '../saved.ts'
import { Servers } from '../source.ts'

const built = spawnSync('cargo', ['build', '-q', '--release', '-p', 'io', '--example', 'trace', '--example', 'reroll'], { cwd: repo, stdio: 'inherit' })
if (built.status !== 0) throw new Error('cargo build -p io --example trace failed')
const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-real-calls-'))
const servers: ChildProcess[] = []
after(() => { for (const s of servers) s.kill('SIGKILL'); endAll(); fs.rmSync(dir, { recursive: true, force: true }) })

const write = (name: string, text: string): string => {
  const file = path.join(dir, name)
  fs.writeFileSync(file, text)
  return file
}
const HEAD = `import { fero } from ${JSON.stringify(new URL('../../server/index.ts', import.meta.url).href)}
const [me, hosts, dir] = process.argv.slice(2)
const at = { server: true, project: 'real-calls', hosts: hosts?.split(','), me: Number(me), dir }
`
const STOCK = write('stock.ts', `${HEAD}
await fero('stock', { ...at, check: (next) => next === undefined || !(next.left < 0) || 'none left', methods: {
  take: { at: 'row', async run(n, ctx) {
    const { left = 1000 } = await ctx.at.get() ?? {}
    await ctx.at.set({ left: left - n })
    return left - n
  } },
  // It waits for its own clock between what it asks, so nothing it was told says when it goes on.
  slow: { at: 'row', async run(n, ctx) {
    const was = await ctx.at.get()
    await new Promise((ok) => setTimeout(ok, 3))
    await ctx.at.set({ left: (was?.left ?? 1000) + n })
  } },
  move: async ([from, to, n], ctx) => {
    const left = await ctx.data[from].take(n)
    await new Promise((ok) => setTimeout(ok, 3))
    const was = await ctx.data[to].get()
    await ctx.data[to].set({ left: n, by: ctx.id(), at: ctx.now() })
    return [left, was === undefined, (await ctx.data[to].get()).left]
  },
  count: async (_, ctx) => Object.keys(await ctx.data.get()).length,
  both: async (n, ctx) => { await Promise.all([ctx.data.tea.take(1), ctx.data['slow' + n].slow(n), ctx.data['both' + n].set({ left: n })]) },
} })
await import(${JSON.stringify(path.join(dir, 'chat.ts'))})
console.log('up')
`)
const CHAT = write('chat.ts', `${HEAD}
await fero('chat', { ...at, rows: 'grouped', methods: {
  say: { at: 'partition', async run(text, ctx) {
    const n = Object.keys(await ctx.at.get() ?? {}).length
    await ctx.at['m' + n].set({ text })
    return n
  } },
} })
`)

/** What a server's recording says its kernel was made with and no one else may have, as text and as a saved call writes bytes. */
const secretsOf = (root: string): string[] => {
  const at = path.join(root, 'runs', fs.readdirSync(path.join(root, 'runs'))[0] as string)
  return fs.readdirSync(at).filter((f) => f.startsWith('node-')).flatMap((f) => {
    const [, hosts = '', disks = '', seed = '', key = ''] = / hosts=(\S+) disks=(\S+) seed=(\S+) key=(\S+) /.exec(fs.readFileSync(path.join(at, f), 'utf8')) ?? []
    return [...hosts.split(','), ...[...disks.split(','), seed, key].filter((x) => x.length > 1).flatMap((x) => [x, Buffer.from(x, 'hex').toString('base64')])]
  })
}
/** The names and texts that are the call's own, each with its caller's number in it; null for one that reads what the others wrote. */
const valuesOf = (c: Cut): string[] | null => {
  switch (c.method) {
    case 'take': return []
    case 'slow': return [String(c.on[0])]
    case 'move': return [(c.arg as string[])[1] as string]
    case 'both': return [`slow${c.arg}`, `both${c.arg}`]
    default: return null
  }
}

/** What a later version of the stock does: takes one too many where the count ends in 07 or 57, and puts one too many in each box whose name ends in 6. */
const CHANGES = [
  ['await ctx.at.set({ left: left - n })', 'await ctx.at.set({ left: left - n - (left % 50 === 7 ? 1 : 0) })'],
  ['await ctx.data[to].set({ left: n,', "await ctx.data[to].set({ left: to.endsWith('6') ? n + 1 : n,"],
] as const
/** Whether a call came to one of those: a take that read such a count, in any of its tries; a move that went on to its box. */
const comesTo = (c: Cut): boolean => {
  if (c.method === 'move') return (c.arg as string[])[1]?.endsWith('6') === true && c.turns.some((t) => t.did.some((d) => d.kind === 'ask' && d.ask.kind === 'write'))
  return c.method === 'take' && c.turns.some((t, i) => {
    // What it is told next answers what it asked, one for one.
    const asked = t.did.flatMap((d) => (d.kind === 'question' ? [d.question] : [])), said = c.turns[i + 1]?.told.flatMap((x) => (x.kind === 'said' ? [x.said] : [])) ?? []
    return asked.some((q, k) => q.writes.length === 0 && said[k]?.said === 'stands' && (said[k] as Any).rows[0]?.value?.left % 50 === 7)
  })
}

type Any = any
/** The line calls 6 and 10 (SHAPES 10.1). */
const READ = 6, STEP = 10
/** A tick on a tape (SHAPES 11.10). */
const TICK = 3

/** A tape file's thread, and its first event's number in the life. */
const numbersOf = (file: string): number[] => path.basename(file).split('-').slice(1).map(Number)
const threadOf = (file: string): number => numbersOf(file)[0] as number
/** The tape files of a start's folder, each thread's first written first. */
const tapes = (at: string): string[] => fs.readdirSync(at).filter((f) => f.startsWith('tape-')).map((f) => path.join(at, f)).sort((a, b) => (numbersOf(a)[1] as number) - (numbersOf(b)[1] as number))
/** Those of a folder's one start's front. */
const front = (root: string): string[] => tapes(path.join(root, 'runs', fs.readdirSync(path.join(root, 'runs'))[0] as string)).filter((f) => threadOf(f) === 0)
/** When a tape file began, its wall time. */
const beganAt = (file: string): number => {
  for (const { kind, body } of eventsSince(file)) if (kind === TICK) return new Reader(body, 8).u64OrBig()
  return Infinity
}
const nameOf = (c: Cut): string => `${c.link}.${c.ask}`
/** A call but for its reads, which are a function. */
const told = ({ read: _, ...call }: Cut): unknown => call
/** And with its takes and its inputs counted from its first, and with whether its client knew its resource, not what of it. */
const placed = (c: Cut): unknown => {
  const [first] = c.turns as [Turn]
  return told({ ...c, learned: c.learned && someCheck(c.rows), turns: c.turns.map((t) => ({ ...t, from: t.from - first.from, takes: t.takes - first.from, input: t.input - first.input })) })
}

/** A tape file with what each read and each step's questions gave left out, as where there was no room for it. */
const without = (file: string): Uint8Array => {
  const w = new Writer(1 << 16)
  w.raw(fs.readFileSync(file).subarray(0, FILE_HEAD))
  for (const { kind, body } of eventsOf(file)) {
    const head = new Reader(body), call = kind === GAVE ? head.u8() : 0
    if (call === READ || call === STEP) head.varint()
    const b = call === READ || call === STEP ? Uint8Array.of(...body.subarray(0, head.at), 0) : body
    w.u8(kind)
    w.varint(b.length)
    w.raw(b)
  }
  return w.copy()
}

/** Whether a call's end is in the turn. */
const ends = (t: Turn): boolean => t.did.some((d) => d.kind === 'end' || d.kind === 'question' && d.question.end !== null)
/** Whether a call ended in its server's life. */
const ended = (c: Cut): boolean => c.turns.some(ends)

/** Whether `without` takes something of the ended call `c` of `line`: what a read or a round of its own questions gave, from the take it came up in to the hand-in behind its end. */
const lost = (line: readonly LineCall[], c: Cut): boolean => {
  const k = c.turns.findLastIndex(ends), by = c.turns[k]?.did.some((d) => d.kind === 'end') ? k : k + 1
  const from = c.turns[0]?.event as number, upTo = line.find((x) => x.kind === KIND.handIn && x.event >= (c.turns[by]?.event as number))?.event ?? Infinity
  return line.some((x) => x.event >= from && x.event <= upTo && x.gave > 0 &&
    (x.kind === KIND.read || x.kind === KIND.step && questionsOf(new Reader(x.body)).some((q) => q.link === c.link && q.ask === c.ask)))
}

test('each call of three real servers, one killed, does the same again, and again from its file alone', { timeout: 120_000 }, async () => {
  const hosts = (await Promise.all([port(), port(), port()])).map((p) => `127.0.0.1:${p}`)
  const dirs = hosts.map((_, me) => {
    const d = path.join(dir, 'servers', `m${me}`)
    fs.mkdirSync(d, { recursive: true })
    return d
  })
  await Promise.all(hosts.map(async (_, me) => {
    const s = servers[me] = spawn(process.execPath, ['--experimental-strip-types', '--no-warnings', STOCK, String(me), hosts.join(','), dirs[me] as string], { stdio: ['ignore', 'pipe', 'inherit'] })
    await once(s.stdout as NodeJS.ReadableStream, 'data')
  }))
  const at = { project: 'real-calls', hosts }
  const stock = await fero('stock', at) as Any, chat = await fero('chat', at) as Any
  const some = (n: number, from: number): Promise<PromiseSettledResult<unknown>[]> => Promise.allSettled(Array.from({ length: n }, (_, k) => {
    const i = from + k
    switch (i % 6) {
      case 0: return stock.data.move(['tea', `box${i}`, 1])
      case 1: return chat.data[`r${i % 4}`].say(`hi ${i}`)
      case 2: return stock.data.count()
      case 3: return stock.data.both(i)
      case 4: return stock.data[`slow${i % 20}`].slow(1)
      default: return stock.data.tea.take(i % 5 === 0 ? 100_000 : 1)
    }
  }))
  /** Six hundred, sixty at a time. */
  const waves = async (from: number): Promise<PromiseSettledResult<unknown>[]> => {
    const all = []
    for (let i = 0; i < 600; i += 60) all.push(...await some(60, from + i))
    return all
  }
  const before = await waves(0)
  const during = some(600, 600)
  await new Promise((ok) => { setTimeout(ok, 20) })
  servers[0]?.kill('SIGKILL')
  const all = [...before, ...await during, ...await waves(1200)]
  assert.ok(all.filter((x) => x.status === 'fulfilled').length > 500)
  await stock.close()
  await chat.close()
  await Promise.all(servers.slice(1).map(async (s) => { const end = once(s, 'exit'); s.kill('SIGTERM'); await end }))

  const out = path.join(dir, 'trace')
  const said = spawnSync(path.join(release, 'examples', 'trace'), ['--out', out, ...dirs], { encoding: 'utf8' }).stdout
  assert.match(said, /^ok trace: 3 servers, 3 lives, \d+ threads, 0 gaps$/m)
  const apps: Readonly<Record<string, App>> = { stock: await appIn(STOCK, 'stock', true), chat: await appIn(CHAT, 'chat', 'grouped') }
  const kept = async (call: Cut, client: Host['client']): Promise<string> => textOf((await save(call, apps[call.table] as App, { client, patience: 40 })).saved)
  const texts: [Cut, string][] = [], ran = new Map<string, number>(), red: string[] = []
  let held = 0
  await alone(async (client) => {
    for (const s of ['s0', 's1', 's2']) {
      const bytes = (file: string): Uint8Array => new Uint8Array(fs.readFileSync(path.join(out, s, file)))
      const files = front(dirs[Number(s[1])] as string), calls = cut([...lineCalls(files)]), whole = !fs.existsSync(path.join(out, s, '1.end'))
      const rerun = cut(lineOf(bytes('1-0.tape'), bytes('1.lines'), 'group', whole))
      // Of a killed life, the replay ends with the thread whose tape is the shortest, and the front's may go on past it: the calls with a part in their last step in common are left out.
      const upTo = whole ? Infinity : Math.min(...[rerun, calls].map((of) => Math.max(...of.flatMap((c) => c.turns.map((t) => t.event)))))
      const open = new Set([...rerun, ...calls].filter((c) => !ended(c) || c.turns.some((t) => t.event >= upTo)).map(nameOf))
      const [both, replayed] = [calls, rerun].map((of) => of.filter((c) => !open.has(nameOf(c)))) as [Cut[], Cut[]]
      assert.equal(both.length, replayed.length, s)
      held += both.length
      for (const [i, c] of both.entries()) assert.deepEqual(told(c), told(replayed[i] as Cut))
      for (const c of calls.slice(-5)) assert.deepEqual(told((callOf(files, c) as { call: Cut }).call), told(c))
      for (const [i, call] of calls.entries()) {
        // One that the kill cut short has nothing to be held to past there.
        if (!ended(call)) continue
        ran.set(s, (ran.get(s) ?? 0) + 1)
        try { texts.push([call, await kept(call, client)]) } catch (e) { red.push(`${s} call ${i}, ${call.method}: ${(e as Error).message}`) }
      }
    }
  })
  assert.deepEqual(red, [])
  assert.ok(held > 500, `${held} held to the replay`)

  // A saved call holds nothing of its server's seed, its keys, its disks or where it is, and no other call's value.
  const secrets = dirs.flatMap((d) => secretsOf(d))
  assert.ok(secrets.length > 20)
  for (const [c, text] of texts) {
    assert.equal(secrets.find((x) => text.includes(x)), undefined, `${c.method} ${nameOf(c)}`)
    const mine = valuesOf(c)
    if (mine !== null) assert.deepEqual([...text.matchAll(/\b(?:box|slow|both|hi )\d+/g)].map(String).filter((x) => !mine.includes(x)), [], `${c.method} ${nameOf(c)}`)
  }

  // A recording in many small files: a call is the same out of the file it came up in and those behind it, and does the same again.
  const root = dirs[(ran.get('s1') ?? 0) > (ran.get('s2') ?? 0) ? 1 : 2] as string, [start = ''] = fs.readdirSync(path.join(root, 'runs'))
  const filesOf = (size: number): string[] => {
    const to = path.join(dir, `files-of-${size}`)
    fs.mkdirSync(to)
    assert.match(spawnSync(path.join(release, 'examples', 'reroll'), [String(size), path.join(root, 'runs', start), to], { encoding: 'utf8' }).stdout, /^ok reroll: \d+ files$/m)
    return front(to)
  }
  const line = [...lineCalls(front(root))], whole = cut(line), files = filesOf(20_000), from = new Set<number>()
  assert.deepEqual(cut([...lineCalls(files)]).map(told), whole.map(told))
  // A file that begins with what a call gave has that call too, at the place it was made.
  const made = new Map(line.map((c) => [c.event, c])), input = (c: LineCall | undefined): number => c?.input as number
  let split = 0
  for (const [i, f] of filesOf(4_000).entries()) {
    const was = made.get(numbersOf(f)[1] as number - 1)
    if (i === 0 || was === undefined || !SAID.has(was.kind)) continue
    const [c, next] = lineCalls([f])
    assert.deepEqual({ ...c, input: 0 }, { ...was, input: 0 })
    if (next !== undefined) assert.equal(input(next) - input(c), input(made.get(next.event)) - input(was))
    split++
  }
  assert.ok(split > 0)
  await alone(async (client) => {
    for (const c of whole.filter((c, i) => i % 20 === 0 && ended(c))) {
      const at = fileOf(files, c), { call } = callOf(files.slice(at), c) as { call: Cut }
      from.add(at)
      assert.deepEqual(placed(call), placed(c))
      assert.equal(await kept(call, client), await kept(c, client))
    }
  })
  assert.ok(from.size > 3 && !from.has(-1))

  // A change to two methods: the calls that come to what it changed go another way, and no other.
  const changed = await appIn(write('changed.ts', CHANGES.reduce((text, [was, is]) => {
    assert.equal(text.split(was).length, 2)
    return text.replace(was, is)
  }, fs.readFileSync(STOCK, 'utf8'))), 'stock', true)
  const code: Readonly<Record<string, App>> = { ...apps, stock: changed }, touched: string[] = [], differ: string[] = []
  await alone(async (client) => {
    for (const [i, [c]] of texts.entries()) {
      if (comesTo(c)) touched.push(`${i} ${c.method}`)
      if ((await runs(plain(c), code[c.table] as App, { client, patience: 40 })).differs !== null) differ.push(`${i} ${c.method}`)
    }
  })
  assert.deepEqual(differ, touched)
  assert.ok(new Set(touched.map((t) => t.split(' ')[1])).size === 2 && touched.length < texts.length / 2, `${touched.length} of ${texts.length}`)

  // And from a line of the log to the call that wrote it, for some lines of each kind of row whose asker is known.
  const log = new Servers(dirs), wrote = new Set<string>(), seen = new Map<string, number>()
  log.more()
  for (const l of log.lines()) {
    const kind = `${l.asked?.method} ${String(keyOf(l.record)[0]).replace(/\d+/, '')}`, n = (seen.get(kind) ?? 0) + 1
    seen.set(kind, n)
    if (l.asked === null || n > 20) continue
    const found = log.call(l)
    // The killed one's last 200 ms are on no disk.
    if (found === null && log.story(l).some((h) => h.server === hosts[0])) continue
    assert.ok(found !== null && 'call' in found, `${l.table} ${l.index}`)
    // One with no method on its line is its call's own write.
    assert.ok(l.asked.method === null ? ['both', 'move'].includes(found.call.method) : found.call.method === l.asked.method)
    wrote.add(found.call.method)
  }
  assert.deepEqual([...wrote].sort(), ['both', 'move', 'say', 'slow', 'take'])

  // A recording with no room for what a call was told says so, and has each call whole that was told all of it in its takes.
  const [file = ''] = front(root), calls = whole.filter(ended), less = path.join(dir, 'less')
  fs.writeFileSync(less, without(file))
  const short = calls.filter((c) => lost(line, c))
  assert.ok(short.length > 0, `none of ${calls.length}`)
  for (const c of short.slice(0, 20)) assert.deepEqual(callOf([less], c), { lacks: 'room' })
  for (const c of calls.filter((c) => !short.includes(c)).slice(0, 20)) assert.deepEqual(told((callOf([less], c) as { call: Cut }).call), told(c))

  // With the files gone that ended before the front's middle one began, a line since is as it was: its story, and its call but for one that came up before.
  const last = log.lines().filter((l) => l.asked !== null).sort((a, b) => a.time - b.time).slice(-40)
  const calledBy = (at: Servers, l: Line): unknown => {
    const found = at.call(l)
    return found !== null && 'call' in found ? placed(found.call) : found
  }
  const were = last.map((l) => [log.story(l), calledBy(log, l)]), folder = path.join(root, 'runs', start), rolled = tapes(path.dirname(files[0] as string))
  log.close()
  for (const f of tapes(folder)) fs.rmSync(f)
  const middle = beganAt(files[files.length >> 1] as string)
  for (const f of rolled) {
    const next = rolled.find((g) => threadOf(g) === threadOf(f) && (numbersOf(g)[1] as number) > (numbersOf(f)[1] as number))
    if (next === undefined || beganAt(next) >= middle) fs.copyFileSync(f, path.join(folder, path.basename(f)))
  }
  const half = new Servers(dirs)
  half.more()
  const since = last.filter((l, i) => {
    const [story, call] = were[i] as [unknown, unknown], now = calledBy(half, l)
    assert.deepEqual(half.story(l), story)
    if (isDeepStrictEqual(now, { lacks: 'start' })) return false
    assert.deepEqual(now, call)
    return true
  })
  half.close()
  assert.ok(since.length > 10, `${since.length} of them`)

  // And those whose call came up in a file that has gone: at another server, or before the first file that this one still has.
  for (const d of dirs) for (const f of front(d)) if (f.endsWith('-0-0')) fs.rmSync(f)
  const late = new Servers(dirs), begins = Math.min(...front(root).map((f) => numbersOf(f)[1] as number))
  late.more()
  const here = new Set(whole.filter((c) => (c.turns[0] as Turn).event >= begins - 1).map(nameOf))
  const gone = late.lines().filter((l) => {
    const [came, more] = late.story(l).filter((h) => h.what === 'asked')
    return l.asked !== null && l.asked.from !== 'own' && l.asked.method !== null && more === undefined && !(came?.server === hosts[dirs.indexOf(root)] && here.has(`${l.asked.link}.${l.asked.ask}`))
  })
  assert.ok(gone.length > 0)
  for (const l of gone.slice(0, 20)) assert.deepEqual(late.call(l), { lacks: 'start' })
  late.close()
  assert.ok(ran.size > 1)
  const one = new Map(texts.map(([c, text]) => [c.method, text]))
  assert.equal(one.size, 6)
  await Promise.all([...one].map(async ([method, text]) => {
    const r = await again(write(`${method}.case`, text), method === 'say' ? CHAT : STOCK)
    assert.deepEqual([r.differs, r.reached, r.repeats], [null, [], true], method)
  }))
})
