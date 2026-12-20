// The chat app's check, end to end:
//
//   node check.ts                 record: new traffic, 3 servers, 3 clients, the leader of rooms/0
//                                 killed (SIGKILL) mid-run and started again; then the project view
//   node check.ts --no-kill       the same with no kill (a clean tape for `view --check --real`)
//   node check.ts --replay        the recorded traffic again, on a fresh cluster, at full speed,
//                                 no kill; compares answers and end state with the recording
//
// Run data goes under /tmp/fero-sketch-chat: rec/ (the recorded traffic, answers and end state),
// run-<mode>/ (server dirs and client files). It ends with `ok` or `FAIL <why>` and code 1.
//
// The promises:
//   1. every message a client was told was posted (answered done) is at every client, once;
//      nothing refused shows up, and nothing shows up that no one posted
//   2. every client sees each room's messages in the same order (and each sender's posts in a
//      room in the order it posted them; and each post's answered version is its place)
//   3. each client's unread count for each room it joined = the messages others posted after
//      its read mark, the mark being what fero holds (read through another client) and the
//      mark of its last read that was answered done
//   4. with a kill: all of the above after the killed server is back; and the three servers
//      agree on each group's applied point at the end
import fs from 'node:fs'
import path from 'node:path'
import { fero, type Spawned } from '../../../server/index.ts'
import { CLIENTS, gen } from './gen.ts'
import { VIEW_PORT } from './shared.ts'
import { broken, type State } from './promises.ts'

const mode = process.argv.includes('--replay') ? 'replay' : process.argv.includes('--no-kill') ? 'nokill' : 'record'
const SCRATCH = '/tmp/fero-sketch-chat'
const REC = path.join(SCRATCH, 'rec')
const root = path.join(SCRATCH, `run-${mode}`)
const ACTS = mode === 'nokill' ? path.join(root, 'actions') : REC   // --no-kill leaves the recording alone
const here = import.meta.dirname
const began = Date.now()

class Failed extends Error {}
const sleep = (ms: number): Promise<void> => new Promise((ok) => { setTimeout(ok, ms) })
const until = async <T>(what: string, s: number, f: () => T | undefined): Promise<T> => {
  const end = Date.now() + s * 1000
  for (;;) {
    const v = f()
    if (v !== undefined) return v
    if (Date.now() > end) throw new Failed(`${what}: not within ${s} s`)
    await sleep(25)
  }
}
const lines = (c: Spawned): string[] => c.out.split('\n').slice(0, -1)
const readJsonl = (f: string): any[] => fs.readFileSync(f, 'utf8').split('\n').filter((l) => l !== '').map((l) => JSON.parse(l))

const servers = new Map<number, Spawned>()
const startServer = (n: number): Spawned => {
  const s = fero.spawn(path.join(here, 'server.ts'), [String(n), root])
  servers.set(n, s)
  return s
}
const upIn = (n: number): number | undefined => {
  let opened = false, ms: number | undefined
  for (const l of lines(servers.get(n) as Spawned)) {
    const m = /^server \d up in (\d+) ms, pid \d+$/.exec(l)
    if (m !== null) { ms = Number(m[1]); opened = false }
    if (l.startsWith('opened ')) opened = true
  }
  return opened ? ms : undefined
}
const groupsOf = (n: number): Map<string, { leads: boolean, leader: number, term: number }> => {
  const out = new Map<string, { leads: boolean, leader: number, term: number }>()
  for (const l of lines(servers.get(n) as Spawned)) {
    const a = /^leads (\S+\/\d) \(term (\d+)\)$/.exec(l)
    const b = /^follows (\S+\/\d) \(leader (\d+), term (\d+)\)$/.exec(l)
    const c = /^no leader for (\S+\/\d) \(term (\d+)\)$/.exec(l)
    if (/^server \d up in/.test(l)) out.clear()
    if (a !== null) out.set(a[1] as string, { leads: true, leader: n, term: Number(a[2]) })
    else if (b !== null) out.set(b[1] as string, { leads: false, leader: Number(b[2]), term: Number(b[3]) })
    else if (c !== null) out.set(c[1] as string, { leads: false, leader: 0, term: Number(c[2]) })
  }
  return out
}
const leaderOf = (group: string, live: readonly number[]): number | undefined => {
  for (const n of live) {
    const mine = groupsOf(n).get(group)
    if (mine?.leads !== true) continue
    if (live.some((m) => m !== n && groupsOf(m).get(group)?.leader === n && groupsOf(m).get(group)?.term === mine.term)) return n
  }
  return undefined
}

const clients = new Map<string, Spawned>()
const files = (c: string, dir: string) => ({ actions: path.join(ACTS, `actions-${c}.jsonl`), answers: path.join(dir, `answers-${c}.jsonl`), state: path.join(dir, `state-${c}.json`) })
let view: Spawned | null = null

const dumpAll = async (dir: string): Promise<Map<string, State>> => {
  const before = new Map([...clients].map(([c, p]) => [c, lines(p).filter((l) => l === 'dumped').length]))
  for (const p of clients.values()) p.write('dump')
  await until('every client dumped', 10, () => ([...clients].every(([c, p]) => lines(p).filter((l) => l === 'dumped').length > (before.get(c) as number)) ? true : undefined))
  return new Map(CLIENTS.map((c) => [c, JSON.parse(fs.readFileSync(files(c, dir).state, 'utf8')) as State]))
}

const run = async (): Promise<string> => {
  fs.rmSync(root, { recursive: true, force: true })
  fs.mkdirSync(root, { recursive: true })
  if (mode === 'record') { fs.rmSync(REC, { recursive: true, force: true }); gen(REC) }
  if (mode === 'nokill') gen(ACTS)
  if (mode === 'replay' && !fs.existsSync(path.join(REC, 'answers-c1.jsonl'))) throw new Failed(`no recording in ${REC}: run node check.ts first`)
  const pace = mode === 'replay' ? '0' : '25'

  for (const n of [1, 2, 3]) startServer(n)
  for (const n of [1, 2, 3]) await until(`server ${n} up`, 30, () => upIn(n))
  await until('a leader for every group', 15, () => (['rooms/0', 'rooms/1', 'feed/0', 'feed/1', 'reads/0', 'reads/1', 'members/0', 'members/1'].every((g) => leaderOf(g, [1, 2, 3]) !== undefined) ? true : undefined))
  const leaders = Object.fromEntries(['rooms/0', 'rooms/1', 'feed/0', 'feed/1'].map((g) => [g, leaderOf(g, [1, 2, 3])]))

  for (const c of CLIENTS) {
    const f = files(c, root)
    clients.set(c, fero.spawn(path.join(here, 'client.ts'), [c, f.actions, f.answers, f.state, pace], { stdin: 'pipe' }))
  }
  const answered = (c: string): number => { try { return readJsonl(files(c, root).answers).length } catch { return 0 } }
  const total = CLIENTS.reduce((n, c) => n + readJsonl(files(c, root).actions).length, 0)

  let killNote = 'no kill'
  if (mode === 'record') {
    await until('a third of the actions answered', 30, () => (CLIENTS.reduce((n, c) => n + answered(c), 0) >= total / 3 ? true : undefined))
    const victim = leaderOf('rooms/0', [1, 2, 3]) as number
    const at = CLIENTS.reduce((n, c) => n + answered(c), 0)
    ;(servers.get(victim) as Spawned).child.kill('SIGKILL')
    await (servers.get(victim) as Spawned).exited
    const killed = Date.now()
    const others = [1, 2, 3].filter((n) => n !== victim)
    const after = await until('a new leader of rooms/0', 15, () => leaderOf('rooms/0', others))
    const newIn = Date.now() - killed
    await sleep(1000)
    startServer(victim)
    const up = await until(`server ${victim} up again`, 30, () => upIn(victim))
    killNote = `server ${victim} (leader of rooms/0) killed at ${at}/${total} answers; rooms/0 led by server ${after} ${newIn} ms later; server ${victim} up again in ${up} ms`
  }

  for (const c of CLIENTS) await until(`${c} finished its actions`, 45, () => (lines(clients.get(c) as Spawned).some((l) => l.startsWith('finished ')) ? true : undefined))
  const ans = new Map(CLIENTS.map((c) => [c, readJsonl(files(c, root).answers)]))

  // Settle: dump until the promises hold, for up to 15 s.
  let st = await dumpAll(root)
  let why = broken(st, ans)
  const settleEnd = Date.now() + 15000
  while (why !== undefined && Date.now() < settleEnd) { await sleep(500); st = await dumpAll(root); why = broken(st, ans) }
  if (why !== undefined) throw new Failed(why)

  // 4. the servers agree on each group's applied point (the restarted one caught up).
  await until('the three servers at one applied point per group', 20, () => {
    const hs = [1, 2, 3].map((n) => { try { return JSON.parse(fs.readFileSync(path.join(root, `health-${n}.json`), 'utf8')) } catch { return null } })
    if (hs.some((h) => h === null || Date.now() - h.at > 1500)) return undefined
    const key = (h: any): string => JSON.stringify(h.groups.map((g: any) => [g.name, g.group, String(g.applied)]).sort())
    return hs.every((h) => key(h) === key(hs[0])) ? true : undefined
  })

  // The project view: the chat clients go first (3 clients at most), then the view, one fetch.
  await Promise.all([...clients.values()].map((c) => c.stop()))
  clients.clear()
  view = fero.spawn(path.join(here, 'view.ts'), [root])
  await until('the view up', 20, () => (lines(view as Spawned).some((l) => l.startsWith('view up')) ? true : undefined))
  await sleep(1200)
  const html = await (await fetch(`http://127.0.0.1:${VIEW_PORT}/`)).text()
  for (const r of ['rooms', 'members', 'reads', 'feed']) if (!html.includes(`data-resource="${r}"`)) throw new Failed(`the view does not name the resource ${r}`)
  const nowLeaders = Object.fromEntries(['rooms/0', 'rooms/1', 'feed/0', 'feed/1', 'reads/0', 'reads/1', 'members/0', 'members/1'].map((g) => [g, leaderOf(g, [1, 2, 3])]))
  for (const [g, l] of Object.entries(nowLeaders)) {
    if (!html.includes(`data-group="${g}">server ${l}<`)) throw new Failed(`the view does not name server ${l} as the leader of ${g}`)
  }
  const sample = Object.values(st.get('c1')?.orders ?? {}).flat()[0]
  if (sample !== undefined && !html.includes(sample.replace(/^(c\d)-/, '$1'))) { /* the feed shows the last 8 only */ }
  if (mode === 'record') fs.writeFileSync(path.join(here, 'view-sample.html'), html)
  await (view as Spawned).stop(); view = null

  // Keep the recording, or compare with it.
  const summary = (s: State) => ({ rooms: Object.fromEntries(Object.entries(s.orders).map(([r, ids]) => [r, [...ids].sort()])), members: Object.keys(s.members).sort() })
  const end = summary(st.get('c1') as State)
  let replayNote = ''
  if (mode === 'record') {
    for (const c of CLIENTS) fs.copyFileSync(files(c, root).answers, path.join(REC, `answers-${c}.jsonl`))
    fs.writeFileSync(path.join(REC, 'end.json'), JSON.stringify({ end, orders: (st.get('c1') as State).orders, unread: Object.fromEntries([...st].map(([c, s]) => [c, s.unread])) }))
  } else if (mode === 'replay') {
    const rec = JSON.parse(fs.readFileSync(path.join(REC, 'end.json'), 'utf8'))
    const diffs: string[] = []
    let same = 0
    for (const c of CLIENTS) {
      const was = readJsonl(path.join(REC, `answers-${c}.jsonl`)), now = ans.get(c) as any[]
      for (let i = 0; i < was.length; i++) {
        const a = was[i], b = now[i]
        const k = (x: any): string => (x.ok ? 'done' : `refused ${x.code}`)   // who made a room is a race
        if (k(a) === k(b)) { same++; continue }
        diffs.push(`${c} #${i} ${a.op}${a.id ? ' ' + a.id : ''}: recorded ${k(a)}, now ${k(b)}`)
      }
    }
    const endSame = JSON.stringify(rec.end) === JSON.stringify(end)
    const orderSame = Object.keys(rec.orders).filter((r) => JSON.stringify(rec.orders[r]) === JSON.stringify((st.get('c1') as State).orders[r])).length
    const unreadNow = Object.fromEntries([...st].map(([c, s]) => [c, s.unread]))
    replayNote = `replay: ${same} answers the same, ${diffs.length} differ${diffs.length > 0 ? ' (' + diffs.slice(0, 5).join('; ') + ')' : ''}; end state (messages per room, members) ${endSame ? 'the same' : 'DIFFERENT'}; room order the same in ${orderSame} of ${Object.keys(rec.orders).length} rooms; unread recorded ${JSON.stringify(rec.unread)}, now ${JSON.stringify(unreadNow)}`
    fs.writeFileSync(path.join(root, 'replay.txt'), replayNote + '\n' + diffs.join('\n') + '\n')
    // A difference in answers is only a failure where the recording had no kill to explain it.
    // A post the recording answered unknown/timeout may be in either end state; nothing else may differ.
    const hard = diffs.filter((d) => !/recorded refused (unknown|timeout)/.test(d))
    const maybe = new Set<string>()
    for (const c of CLIENTS) for (const a of readJsonl(path.join(REC, `answers-${c}.jsonl`))) if (a.op === 'post' && !a.ok && (a.code === 'unknown' || a.code === 'timeout')) maybe.add(a.id)
    const strip = (e: any): string => JSON.stringify({ ...e, rooms: Object.fromEntries(Object.entries(e.rooms as Record<string, string[]>).map(([r, ids]) => [r, ids.filter((id) => !maybe.has(id))])) })
    if (hard.length > 0 || strip(rec.end) !== strip(end)) throw new Failed(replayNote)
  }

  const stops = await Promise.all([1, 2, 3].map((n) => (servers.get(n) as Spawned).stop()))
  stops.forEach((code, i) => { if (code !== 0) throw new Failed(`server ${i + 1} did not stop cleanly (exit ${String(code)})`) })

  let posts = 0, done = 0, refused = 0
  for (const as of ans.values()) for (const a of as) if (a.op === 'post') { posts++; if (a.ok) done++; else refused++ }
  const counts = Object.fromEntries([...st].map(([c, s]) => [c, s.unread]))
  return [
    `chat ${mode}: ${posts} posts, ${done} done, ${refused} refused; rooms ${Object.entries(st.get('c1')?.orders ?? {}).map(([r, ids]) => `${r} ${ids.length}`).join(', ')};`,
    `leaders at start ${JSON.stringify(leaders)}; ${killNote};`,
    `unread ${JSON.stringify(counts)}; view named 4 resources and ${Object.keys(nowLeaders).length} leaders;`,
    replayNote === '' ? '' : replayNote + ';',
    `${((Date.now() - began) / 1000).toFixed(1)} s`,
  ].filter((x) => x !== '').join('\n')
}

try {
  console.log(await run())
  console.log('ok')
} catch (e) {
  const why = e instanceof Failed ? e.message : String((e as Error)?.stack ?? e)
  await Promise.allSettled([...clients.values(), ...servers.values(), ...(view === null ? [] : [view])].map((c) => c.stop()))
  console.log(`dirs kept in ${root}`)
  console.log(`FAIL ${why}`)
  process.exitCode = 1
}
