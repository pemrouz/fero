// The bookings app's check, end to end:
//
//   node check.ts [--via write|method|blind] [--no-kill] [--keep] [--seed <n>]
//
// 1. Starts three servers, seeds 3 rooms x 8 hours, and runs three clients at once. Their actions
//    come from JSON-lines files made here from a seeded draw; in step with each other, they race
//    for the same slots, cancel, and race again. Mid-run it kills the leader of `slots/0` with
//    SIGKILL and starts it again on its dir.
// 2. Reads the end state (dump.ts) and checks the app's promises:
//    P1 no slot is ever held by two people: in the history the deriver keeps, a slot goes from
//       held to held never, and every `ok` is one record of the history;
//    P2 every booking answered ok is in the history at its version, and in the end state unless
//       its holder's later cancel was answered ok; every booking answered taken saw someone else;
//    P3 every cancel answered ok freed the slot, and some freed slot was then booked by another;
//    P4 each person's list and each room's free count, as derived, equal the slots' own rows,
//       and so do the counts each server prints from its own copy;
//    P5 (with the kill) the promises above, on the end state after the restart; the restarted
//       server agrees.
// 3. Replay: puts every recorded action in one file, in the order the slots' versions give, runs
//    it with one client against a fresh cluster, and compares each answer and the end state.
// It ends `ok` or `FAIL <why>` with exit code 1. `--via blind` books with no version guard (a
// planted mistake): the check must FAIL on P1. Run data goes under /tmp/fero-sketch-bookings.
import fs from 'node:fs'
import path from 'node:path'
import { fero, type Spawned } from '../../../server/index.ts'

const args = process.argv.slice(2)
const opt = (name: string, d: string): string => { const i = args.indexOf(name); return i >= 0 ? (args[i + 1] ?? d) : d }
const VIA = opt('--via', 'write')
const KILL = !args.includes('--no-kill')
const KEEP = args.includes('--keep')
const SEED = Number(opt('--seed', '7'))

const ROOMS = ['r1', 'r2', 'r3']
const HOURS = ['09', '10', '11', '12', '13', '14', '15', '16']
const PEOPLE = [['ana', 'ben'], ['cat', 'dan'], ['eve', 'fay']] // client k books for these alone
const ROUNDS = 60
const PERIOD_MS = 80

const file = (name: string): string => path.join(import.meta.dirname, name)
const scratch = '/tmp/fero-sketch-bookings'
fs.mkdirSync(scratch, { recursive: true })
const top = fs.mkdtempSync(path.join(scratch, 'check-'))
const began = Date.now()

class Failed extends Error {}
const sleep = (ms: number): Promise<void> => new Promise((ok) => { setTimeout(ok, ms) })
const until = async <T>(what: string, s: number, f: () => T | undefined): Promise<T> => {
  const end = Date.now() + s * 1000
  for (;;) {
    const v = f()
    if (v !== undefined) return v
    if (Date.now() > end) throw new Failed(`${what}: not within ${s} s`)
    await sleep(20)
  }
}
const lines = (c: Spawned): string[] => c.out.split('\n').slice(0, -1)
const readJsonl = (f: string): any[] => fs.readFileSync(f, 'utf8').split('\n').filter((l) => l !== '').map((l) => JSON.parse(l))
const writeJsonl = (f: string, xs: unknown[]): void => { fs.writeFileSync(f, xs.map((x) => JSON.stringify(x)).join('\n') + '\n') }

// ---- the draw ----
const rand = ((a: number) => () => { a = (a + 0x6d2b79f5) | 0; let t = Math.imul(a ^ (a >>> 15), 1 | a); t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t; return ((t ^ (t >>> 14)) >>> 0) / 4294967296 })(SEED)
const pick = <T>(xs: readonly T[]): T => xs[Math.floor(rand() * xs.length)] as T
const SLOTS = ROOMS.flatMap((r) => HOURS.map((h) => `${r}-${h}`))
const draw = (): any[][] => {
  const files: any[][] = PEOPLE.map(() => [])
  const tried: Array<Map<string, string[]>> = PEOPLE.map((ps) => new Map(ps.map((p) => [p, []])))
  let hot = ''
  for (let round = 0; round < ROUNDS; round++) {
    const phase = round % 5
    if (phase === 0) hot = pick(SLOTS)
    PEOPLE.forEach((ps, k) => {
      const f = files[k] as any[]
      f.push({ op: 'tick', at: round * PERIOD_MS })
      const [a, b] = ps as [string, string]
      if (phase === 0) f.push({ op: 'book', who: a, slot: hot })          // all three race for one slot
      else if (phase === 1) f.push({ op: 'cancel', who: a, slot: hot })   // its winner lets it go
      else if (phase === 2) f.push({ op: 'book', who: b, slot: hot })     // and the others race again
      else if (rand() < 0.6) {
        const who = pick(ps), slot = pick(SLOTS)
        ;(tried[k]?.get(who) as string[]).push(slot)
        f.push({ op: 'book', who, slot })
      } else {
        const who = pick(ps), mine = tried[k]?.get(who) as string[]
        f.push({ op: 'cancel', who, slot: mine.length > 0 ? pick(mine) : pick(SLOTS) })
      }
    })
  }
  return files
}

// ---- a cluster ----
interface Cluster { root: string, servers: Map<number, Spawned> }
const startServer = (c: Cluster, n: number): Spawned => {
  const s = fero.spawn(file('server.ts'), [String(n), c.root])
  c.servers.set(n, s)
  return s
}
const readyCount = (s: Spawned): number => lines(s).filter((l) => l === 'ready').length
const startCluster = async (root: string): Promise<Cluster> => {
  const c: Cluster = { root, servers: new Map() }
  for (const n of [1, 2, 3]) startServer(c, n)
  for (const n of [1, 2, 3]) await until(`server ${n} ready`, 30, () => (readyCount(c.servers.get(n) as Spawned) > 0 ? true : undefined))
  return c
}
const groupsOf = (s: Spawned, n: number): Map<string, { leads: boolean, leader: number, term: number }> => {
  const out = new Map<string, { leads: boolean, leader: number, term: number }>()
  for (const l of lines(s)) {
    const a = /^leads (\w+\/\d) \(term (\d+)\)$/.exec(l)
    const b = /^follows (\w+\/\d) \(leader (\d+), term (\d+)\)$/.exec(l)
    if (a !== null) out.set(a[1] as string, { leads: true, leader: n, term: Number(a[2]) })
    else if (b !== null) out.set(b[1] as string, { leads: false, leader: Number(b[2]), term: Number(b[3]) })
    else if (/^no leader for (\w+\/\d)/.test(l)) out.delete(/^no leader for (\w+\/\d)/.exec(l)?.[1] as string)
  }
  return out
}
const leaderOf = (c: Cluster, group: string, live: number[]): number | undefined => {
  for (const n of live) {
    const mine = groupsOf(c.servers.get(n) as Spawned, n).get(group)
    if (mine?.leads !== true) continue
    if (live.some((m) => m !== n && groupsOf(c.servers.get(m) as Spawned, m).get(group)?.leader === n)) return n
  }
  return undefined
}
const lastFree = (s: Spawned): string | undefined => lines(s).filter((l) => l.startsWith('free ')).at(-1)
const stopCluster = async (c: Cluster): Promise<void> => {
  const codes = await Promise.all([...c.servers.values()].map((s) => s.stop()))
  codes.forEach((code, i) => { if (code !== 0) throw new Failed(`server ${i + 1} did not stop cleanly (exit ${String(code)})`) })
}
const runClient = async (actions: string, answers: string, extra: string[] = []): Promise<void> => {
  const c = fero.spawn(file('client.ts'), [actions, answers, '--via', VIA, ...extra])
  const code = await c.exited
  if (code !== 0) throw new Failed(`client ${path.basename(actions)} ended ${String(code)}`)
}
const dump = async (root: string): Promise<{ slots: Record<string, any>, views: Record<string, any> }> => {
  const out = path.join(root, 'dump.json')
  const c = fero.spawn(file('dump.ts'), [out])
  const code = await c.exited
  if (code !== 0 || !lines(c).some((l) => l.startsWith('dumped '))) throw new Failed(`the end state did not settle: ${lines(c).at(-1) ?? ''}`)
  return JSON.parse(fs.readFileSync(out, 'utf8'))
}

// ---- the promises ----
interface Ans { i: number, op: string, who: string, slot: string, answer: string, v?: string, by?: string | null, client: number }
const cmpV = (a: string, b: string): number => (a.length - b.length) || (a < b ? -1 : a > b ? 1 : 0)
/** Each slot's history from the derived `h:` rows, in version order. */
const historyOf = (views: Record<string, any>): Map<string, Array<{ v: string, by: string | null, was: string | null }>> => {
  const h = new Map<string, Array<{ v: string, by: string | null, was: string | null }>>()
  for (const [k, row] of Object.entries(views)) {
    const m = /^h:([^:]+):(\w+)$/.exec(k)
    if (m === null) continue
    const list = h.get(m[1] as string) ?? []
    list.push({ v: m[2] as string, by: row.by, was: row.was })
    h.set(m[1] as string, list)
  }
  for (const list of h.values()) list.sort((a, b) => cmpV(a.v, b.v))
  return h
}

const promises = (end: { slots: Record<string, any>, views: Record<string, any> }, answers: Ans[], servers: Spawned[]): string[] => {
  const { slots, views } = end
  const said: string[] = []
  const hist = historyOf(views)
  if (Object.keys(slots).length !== SLOTS.length) throw new Failed(`the end state has ${Object.keys(slots).length} slots, not ${SLOTS.length}`)
  // P1: never held to held; the history ends at the slot's own row.
  let changes = 0
  for (const slot of SLOTS) {
    const list = hist.get(slot) ?? []
    if (list.length === 0) throw new Failed(`P1: no history for ${slot}`)
    for (let j = 1; j < list.length; j++) {
      const a = list[j - 1] as { by: string | null }, b = list[j] as { v: string, by: string | null, was: string | null }
      if (a.by !== null && b.by !== null) throw new Failed(`P1: ${slot} went from ${a.by} to ${b.by} at version ${b.v} with no cancel between: a double booking`)
      if (a.by !== null && b.by === null && b.was !== a.by) throw new Failed(`P1: ${slot} was freed at ${b.v} naming ${b.was}, but ${a.by} held it`)
      changes++
    }
    if ((list.at(-1) as { by: string | null }).by !== slots[slot].by) throw new Failed(`P1: ${slot}'s history ends with ${(list.at(-1) as { by: unknown }).by}, its row says ${slots[slot].by}`)
  }
  const okBooks = answers.filter((a) => a.op === 'book' && a.answer === 'ok')
  const books = answers.filter((a) => a.op === 'book')
  // Two people told ok for one slot at one version would be a double booking too.
  const seenAt = new Map<string, string>()
  for (const a of okBooks) {
    const k = `${a.slot}@${a.v}`
    if (seenAt.has(k) && seenAt.get(k) !== a.who) throw new Failed(`P1: ${seenAt.get(k)} and ${a.who} were both told ok for ${a.slot} at ${a.v}`)
    seenAt.set(k, a.who)
  }
  said.push(`P1 ok: ${SLOTS.length} slots, ${changes} changes in their history, no held-to-held`)

  // P2: each ok book at its version; each taken one saw another holder; the end state.
  const at = (slot: string, v: string | undefined): { by: string | null, was: string | null } | undefined => hist.get(slot)?.find((x) => x.v === v)
  for (const a of okBooks) {
    const h = at(a.slot, a.v)
    if (h === undefined || h.by !== a.who) throw new Failed(`P2: ${a.who} was told ok for ${a.slot} at ${a.v}, but the history there says ${JSON.stringify(h)}`)
  }
  const taken = books.filter((a) => a.answer === 'taken')
  for (const a of taken) {
    const h = at(a.slot, a.v)
    if (h === undefined || h.by === a.who || h.by === null) throw new Failed(`P2: ${a.who} was told taken for ${a.slot} at ${a.v}, but the history there says ${JSON.stringify(h)}`)
  }
  // The end: a person holds a slot iff their last ok answer on it is a book.
  const last = new Map<string, Ans>()
  for (const a of answers.filter((x) => (x.op === 'book' || x.op === 'cancel') && x.answer === 'ok')) {
    const k = `${a.who} ${a.slot}`
    const before = last.get(k)
    if (before === undefined || cmpV(before.v as string, a.v as string) < 0) last.set(k, a)
  }
  for (const [k, a] of last) {
    const holds = slots[a.slot].by === a.who
    if (a.op === 'book' && !holds) throw new Failed(`P2: ${k}: told ok to book (at ${a.v}) and never told ok to cancel after, but the slot is held by ${slots[a.slot].by}`)
    if (a.op === 'cancel' && holds) throw new Failed(`P2: ${k}: told ok to cancel at ${a.v}, but still holds the slot`)
  }
  for (const [slot, row] of Object.entries(slots)) {
    if (row.by !== null && last.get(`${row.by} ${slot}`)?.op !== 'book') throw new Failed(`P2: ${row.by} holds ${slot}, but no answer told them ok`)
  }
  const errors = answers.filter((a) => a.answer.startsWith('error'))
  if (errors.length > 0) throw new Failed(`P2: ${errors.length} answers were errors, the first ${JSON.stringify(errors[0])}`)
  said.push(`P2 ok: ${okBooks.length} books ok, ${taken.length} taken, ${books.filter((a) => a.by === 'seen').length} learned by reading after an unknown answer, ${answers.filter((a) => (a as any).tries > 1).length} answers after a lost guard (conflict) or an unknown, end state agrees`)

  // P3: each ok cancel freed the slot; a freed slot booked again by another, both answered ok.
  const okCancels = answers.filter((a) => a.op === 'cancel' && a.answer === 'ok')
  let rebooked = 0
  for (const a of okCancels) {
    const list = hist.get(a.slot) ?? []
    const j = list.findIndex((x) => x.v === a.v)
    if (a.by !== 'seen' && (j < 0 || list[j]?.by !== null)) throw new Failed(`P3: ${a.who}'s cancel of ${a.slot} at ${a.v} was answered ok, but the history there is ${JSON.stringify(list[j])}`)
    const next = list.slice(j + 1).find((x) => x.by !== null)
    if (next !== undefined && next.by !== a.who && okBooks.some((b) => b.slot === a.slot && b.v === next.v && b.who === next.by)) rebooked++
  }
  if (rebooked === 0) throw new Failed('P3: no slot was cancelled and then booked by another person')
  said.push(`P3 ok: ${okCancels.length} cancels ok, each freed its slot; ${rebooked} freed slots booked again by another`)

  // P4: the derived list and counts against the slots' rows, and each server's own count.
  for (const [k] of Object.entries(views)) {
    const m = /^my:(\w+):(.+)$/.exec(k)
    if (m !== null && slots[m[2] as string]?.by !== m[1]) throw new Failed(`P4: ${k} is in ${m[1]}'s list, but ${m[2]} is held by ${slots[m[2] as string]?.by}`)
  }
  const free: Record<string, number> = {}
  let held = 0
  for (const [slot, row] of Object.entries(slots)) {
    if (row.by !== null) { held++; if (views[`my:${row.by}:${slot}`] !== 1) throw new Failed(`P4: ${row.by} holds ${slot}, but it is not in their list`) }
    free[row.room] = (free[row.room] ?? 0) + (row.by === null ? 1 : 0)
    if (views[`free:${row.room}:${row.hour}`] !== (row.by === null ? 1 : 0)) throw new Failed(`P4: free:${row.room}:${row.hour} is ${views[`free:${row.room}:${row.hour}`]}, the slot is held by ${row.by}`)
  }
  const want = `free ${Object.keys(free).sort().map((r) => `${r}=${free[r]}`).join(' ')} held ${held}`
  servers.forEach((s, i) => { if (lastFree(s) !== want) throw new Failed(`P4: server ${i + 1} last printed "${lastFree(s)}", want "${want}"`) })
  said.push(`P4 ok: lists and counts agree, ${want}`)
  return said
}

// ---- the run ----
const live: Cluster[] = []
const kids: Spawned[] = []
const run = async (): Promise<string[]> => {
  const out: string[] = []
  const rec = path.join(top, 'recorded')
  fs.mkdirSync(rec, { recursive: true })
  const files = draw()
  writeJsonl(path.join(rec, 'seed.jsonl'), [{ op: 'seed', rooms: ROOMS, hours: HOURS }])
  files.forEach((f, k) => { writeJsonl(path.join(rec, `c${k + 1}.jsonl`), f) })

  const c = await startCluster(path.join(top, 'data'))
  live.push(c)
  await runClient(path.join(rec, 'seed.jsonl'), path.join(rec, 'seed.answers.jsonl'))
  const start = Date.now() + 1500
  const clients = PEOPLE.map((_, k) => fero.spawn(file('client.ts'), [path.join(rec, `c${k + 1}.jsonl`), path.join(rec, `c${k + 1}.answers.jsonl`), '--via', VIA, '--start', String(start)]))
  kids.push(...clients)

  let victim = 0
  if (KILL) {
    await sleep(start - Date.now() + ROUNDS * PERIOD_MS / 3)
    victim = await until('the leader of slots/0', 10, () => leaderOf(c, 'slots/0', [1, 2, 3]))
    const s = c.servers.get(victim) as Spawned
    s.child.kill('SIGKILL')
    await s.exited
    const others = [1, 2, 3].filter((n) => n !== victim)
    const t = Date.now()
    const after = await until('a new leader of slots/0', 15, () => leaderOf(c, 'slots/0', others))
    out.push(`killed server ${victim} (leader of slots/0) with SIGKILL mid-run; server ${after} leads it ${Date.now() - t} ms later`)
    startServer(c, victim)
  }
  const codes = await Promise.race([Promise.all(clients.map((x) => x.exited)), sleep(60000).then(() => null)])
  if (codes === null) throw new Failed('the clients did not finish within 60 s')
  codes.forEach((code, k) => { if (code !== 0) throw new Failed(`client ${k + 1} ended ${String(code)}`) })
  if (KILL) await until(`server ${victim} ready again`, 30, () => (readyCount(c.servers.get(victim) as Spawned) > 0 ? true : undefined))

  const answers: Ans[] = files.flatMap((_, k) => readJsonl(path.join(rec, `c${k + 1}.answers.jsonl`)).map((a) => ({ ...a, client: k })))
  const end = await dump(c.root)
  fs.copyFileSync(path.join(c.root, 'dump.json'), path.join(rec, 'end.json'))
  // The servers print their counts every 250 ms: give the restarted one time to catch up.
  const truth = Object.values(end.slots)
  const heldN = truth.filter((r: any) => r.by !== null).length
  for (const n of [1, 2, 3]) await until(`server ${n} printing held ${heldN}`, 20, () => (lastFree(c.servers.get(n) as Spawned)?.endsWith(`held ${heldN}`) === true ? true : undefined))
  out.push(...promises(end, answers, [1, 2, 3].map((n) => c.servers.get(n) as Spawned)))
  if (KILL) out.push(`P5 ok: P1 to P4 hold after server ${victim} was killed and started again; it agrees`)
  await stopCluster(c)
  live.pop()

  // ---- the replay: every action in one file, in the slots' version order ----
  const acts = files.map((f) => f)
  const serial = answers.filter((a) => a.op === 'book' || a.op === 'cancel').map((a) => ({ a, act: (acts[a.client] as any[])[a.i - 1] }))
  // Per slot by the version the answer rests on; at one version the ok (which made it) first.
  serial.sort((x, y) => (x.a.slot < y.a.slot ? -1 : x.a.slot > y.a.slot ? 1 : 0) || cmpV(x.a.v ?? '', y.a.v ?? '') || ((x.a.answer === 'ok' ? 0 : 1) - (y.a.answer === 'ok' ? 0 : 1)) || x.a.i - y.a.i)
  const rep = path.join(top, 'replay')
  fs.mkdirSync(rep, { recursive: true })
  writeJsonl(path.join(rep, 'actions.jsonl'), [{ op: 'seed', rooms: ROOMS, hours: HOURS }, ...serial.map((x) => x.act)])
  const c2 = await startCluster(path.join(top, 'replay-data'))
  live.push(c2)
  await runClient(path.join(rep, 'actions.jsonl'), path.join(rep, 'answers.jsonl'))
  const end2 = await dump(c2.root)
  const got = readJsonl(path.join(rep, 'answers.jsonl')).slice(1)
  let differ = 0
  const diffs: string[] = []
  serial.forEach((x, j) => {
    const g = got[j] as Ans
    if (g.answer !== x.a.answer) { differ++; if (diffs.length < 3) diffs.push(`${x.a.op} ${x.a.who} ${x.a.slot}: recorded ${x.a.answer}, replayed ${g.answer}`) }
  })
  const endDiff = SLOTS.filter((s) => end.slots[s].by !== end2.slots[s].by || end.slots[s].was !== end2.slots[s].was)
  const viewKeys = (v: Record<string, any>): string => Object.keys(v).filter((k) => k.startsWith('my:') || k.startsWith('free:')).sort().map((k) => `${k}=${v[k]}`).join(',')
  await stopCluster(c2)
  live.pop()
  if (differ > 0 || endDiff.length > 0 || viewKeys(end.views) !== viewKeys(end2.views)) {
    throw new Failed(`replay: ${differ} of ${serial.length} answers differ (${diffs.join('; ')}); ${endDiff.length} slots differ at the end${viewKeys(end.views) !== viewKeys(end2.views) ? '; the lists or counts differ' : ''}`)
  }
  out.push(`replay ok: ${serial.length} actions in one file on a fresh cluster, every answer and the end state (slots, lists, counts) the same`)
  out.push(`via ${VIA}; ${((Date.now() - began) / 1000).toFixed(1)} s; dirs ${KEEP ? `kept in ${top}` : 'removed'}`)
  return out
}

try {
  for (const l of await run()) console.log(l)
  if (!KEEP) fs.rmSync(top, { recursive: true, force: true })
  console.log('ok')
} catch (e) {
  const why = e instanceof Failed ? e.message : String((e as Error)?.stack ?? e)
  await Promise.allSettled([...kids, ...live.flatMap((c) => [...c.servers.values()])].map((s) => s.stop()))
  console.log(`run kept in ${top}`)
  console.log(`FAIL ${why}`)
  process.exitCode = 1
}
