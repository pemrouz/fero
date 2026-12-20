// A bookings client: it reads its actions from a JSON-lines file, does each in order, and writes
// each action's answer as a JSON line to another file.
//
//   node client.ts <actions.jsonl> <answers.jsonl> [--via write|method|blind] [--pace <ms>] [--start <epoch ms>]
//
// Actions (one JSON object a line):
//   { "op": "seed", "rooms": ["r1"], "hours": ["09"] }   every slot made free (a plain set)
//   { "op": "book", "who": "ana", "slot": "r1-09" }       answer ok | taken | error:<code>
//   { "op": "cancel", "who": "ana", "slot": "r1-09" }     answer ok | not-mine | error:<code>
//   { "op": "sleep", "ms": 100 }
//   { "op": "tick", "at": 1200 }   wait until --start + at ms (so racing clients act together)
// Each answer line: { i, op, who, slot, answer, v, tries, at }, v the slot's version that the
// answer rests on (the ack's version, or the version read in the view).
//
// Where the read-then-write happens: the client reads the slot (and its version) from `views`,
// which the servers derive from `slots`; it writes with `if: { version }`, and the leader of the
// slot's group refuses the write `conflict` if anyone wrote the slot since. With `--via method`
// the guarded write runs inside the `book` method on the leader instead; the read is still here.
//
// It prints `opened`, `answered <n>` every 20 answers, then `finished <n>`, and exits.
import fs from 'node:fs'
import { FeroError, fero } from '../../../server/index.ts'

const PROJECT = 'bookings'
const HOSTS = ['127.0.0.1:47411', '127.0.0.1:47412', '127.0.0.1:47413']

const args = process.argv.slice(2)
const [actionsFile, answersFile] = args
if (actionsFile === undefined || answersFile === undefined) {
  console.error('usage: node client.ts <actions.jsonl> <answers.jsonl> [--via write|method|blind] [--pace <ms>]')
  process.exit(2)
}
const opt = (name: string, d: string): string => { const i = args.indexOf(name); return i >= 0 ? (args[i + 1] ?? d) : d }
const via = opt('--via', 'write')
const pace = Number(opt('--pace', '0'))
const start = Number(opt('--start', String(Date.now())))

const sleep = (ms: number): Promise<void> => new Promise((ok) => { setTimeout(ok, ms) })

let link: Awaited<ReturnType<typeof fero.connect>> | undefined
process.on('SIGINT', () => { link?.close(); process.exit(0) })

link = await fero.connect(PROJECT)
const slots = await fero('slots', { hosts: HOSTS })
const views = await fero('views', { hosts: HOSTS })

interface State { by: string | null, v: string }
let rows: Record<string, any> = {}
;(views.data as any).connect((value: Record<string, any>) => { rows = value })
console.log('opened')

const stateOf = (slot: string): State | undefined => rows[`s:${slot}`] as State | undefined
/** Waits until the view holds the slot and `ok(state)`, at most `ms`. */
const waitState = async (slot: string, ok: (s: State) => boolean, ms: number): Promise<State | undefined> => {
  const end = Date.now() + ms
  for (;;) {
    const s = stateOf(slot)
    if (s !== undefined && ok(s)) return s
    if (Date.now() > end) return s
    await sleep(10)
  }
}
/** Version texts of one slot compare with < (a length digit first, then base-32 digits). */
const atOrPast = (v: string, w: string): boolean => v.length > w.length || (v.length === w.length && v >= w)
/** Read-your-writes: the view is derived, so it may not show this client's own write yet. Wait. */
const ownWrite = async (slot: string, version: string): Promise<void> => {
  await waitState(slot, (x) => atOrPast(x.v, version), 5000)
}
const parts = (slot: string): { room: string, hour: string } => {
  const m = /^(\w+)-(\w+)$/.exec(slot)
  if (m === null) throw new Error(`bad slot ${slot}`)
  return { room: m[1] as string, hour: m[2] as string }
}
const codeOf = (e: unknown): string => (e instanceof FeroError ? e.code : String(e))

interface Answer { answer: string, v?: string, tries: number, by?: string | null }
const TRIES = 30

/** Books `slot` for `who`: read the slot in the view, then a guarded write; again on a conflict. */
const book = async (who: string, slot: string): Promise<Answer> => {
  const { room, hour } = parts(slot)
  let tried = false
  for (let t = 1; t <= TRIES; t++) {
    const s = await waitState(slot, () => true, 5000)
    if (s === undefined) return { answer: 'error:no-slot', tries: t }
    if (s.by === who) return { answer: 'ok', v: s.v, tries: t, by: tried ? 'seen' : 'already' }
    if (s.by !== null) return { answer: 'taken', v: s.v, tries: t, by: s.by }
    tried = true
    try {
      if (via === 'method') {
        const r = await (slots.data as any)[slot].book({ room, hour, who, v: s.v }) as { ok: boolean, version?: string, current?: string }
        if (r.ok) { await ownWrite(slot, r.version as string); return { answer: 'ok', v: r.version, tries: t } }
        await waitState(slot, (x) => x.v !== s.v, 3000)
        continue
      }
      // --via blind is a planted mistake for the check: the same write with no version guard.
      const ack = await slots.set([slot], { room, hour, by: who, was: null }, via === 'blind' ? {} : { if: { version: s.v } }) as { version: string }
      await ownWrite(slot, ack.version)
      return { answer: 'ok', v: ack.version, tries: t }
    } catch (e) {
      const code = codeOf(e)
      if (code === 'conflict') { await waitState(slot, (x) => x.v !== s.v, 3000); continue }
      if (code === 'unknown' || code === 'timeout') { await sleep(300); await waitState(slot, (x) => x.v !== s.v, 3000); continue }
      return { answer: `error:${code}`, tries: t }
    }
  }
  return { answer: 'error:tries', tries: TRIES }
}

/** Cancels `who`'s booking of `slot`: a guarded write of the slot free, `was` naming `who`. */
const cancel = async (who: string, slot: string): Promise<Answer> => {
  const { room, hour } = parts(slot)
  let tried = false
  for (let t = 1; t <= TRIES; t++) {
    const s = await waitState(slot, () => true, 5000)
    if (s === undefined) return { answer: 'error:no-slot', tries: t }
    if (s.by !== who) return tried ? { answer: 'ok', v: s.v, tries: t, by: 'seen' } : { answer: 'not-mine', v: s.v, tries: t, by: s.by }
    tried = true
    try {
      const ack = await slots.set([slot], { room, hour, by: null, was: who }, { if: { version: s.v } }) as { version: string }
      await ownWrite(slot, ack.version)
      return { answer: 'ok', v: ack.version, tries: t }
    } catch (e) {
      const code = codeOf(e)
      if (code === 'conflict') { await waitState(slot, (x) => x.v !== s.v, 3000); continue }
      if (code === 'unknown' || code === 'timeout') { await sleep(300); await waitState(slot, (x) => x.v !== s.v, 3000); continue }
      return { answer: `error:${code}`, tries: t }
    }
  }
  return { answer: 'error:tries', tries: TRIES }
}

const seed = async (rooms: string[], hours: string[]): Promise<Answer> => {
  const acks = []
  for (const room of rooms) for (const hour of hours) acks.push(slots.set([`${room}-${hour}`], { room, hour, by: null, was: null }))
  await Promise.all(acks)
  // Wait until the view holds every slot, so the first book finds it.
  for (const room of rooms) for (const hour of hours) await waitState(`${room}-${hour}`, () => true, 10000)
  return { answer: 'ok', tries: 1 }
}

const actions = fs.readFileSync(actionsFile, 'utf8').split('\n').filter((l) => l.trim() !== '').map((l) => JSON.parse(l))
const out = fs.openSync(answersFile, 'w')
let i = 0
for (const a of actions) {
  i++
  let r: Answer
  try {
    if (a.op === 'seed') r = await seed(a.rooms, a.hours)
    else if (a.op === 'book') r = await book(a.who, a.slot)
    else if (a.op === 'cancel') r = await cancel(a.who, a.slot)
    else if (a.op === 'sleep') { await sleep(a.ms); continue }
    else if (a.op === 'tick') { await sleep(start + a.at - Date.now()); continue }
    else r = { answer: 'error:bad-op', tries: 0 }
  } catch (e) {
    r = { answer: `error:${codeOf(e)}`, tries: 0 }
  }
  fs.writeSync(out, JSON.stringify({ i, op: a.op, who: a.who, slot: a.slot, ...r, at: Date.now() }) + '\n')
  if (i % 20 === 0) console.log(`answered ${i}`)
  if (pace > 0) await sleep(pace)
}
fs.closeSync(out)
console.log(`finished ${i}`)
link.close()
process.exit(0)
