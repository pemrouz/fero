// A chat client:
//
//   node client.ts <me> <actions.jsonl> <answers.jsonl> <state.json> [<pace ms>]
//
// It reads its actions, one JSON line each, and does them in turn, one at a time:
//   { "op": "make", "room": "lobby", "name": "Lobby" }   make a room, only if never made (version '10')
//   { "op": "join", "room": "lobby" }                    become a member
//   { "op": "post", "room": "lobby", "id": "c1-4", "text": "..." }   the room's `post` method; on
//                                                        unknown/timeout: read to learn, post again
//   { "op": "read", "room": "lobby" }                    read the room: the read mark moves to its last message
//   { "op": "pause", "ms": 40 }
// and writes each action's answer as a JSON line to <answers.jsonl>:
//   { "i": 3, "op": "post", "ok": true, "v": "1B" }  or  { "i": 3, "op": "post", "ok": false, "code": "timeout" }
// It waits <pace> ms (default 25) between actions; 0 is full speed.
//
// It holds `feed`, `reads` and `members` live. A room's messages, in order, are the feed row's
// messages sorted by v (the version of the record that wrote each one). Its unread count for a
// room it joined = the messages in that order after its read mark (its own `reads` row, as fero
// holds it) that others posted. It prints `unread <json>` when the counts change, `finished <n>`
// at the end of its actions, and on the line `dump` from its input writes its state to
// <state.json> and prints `dumped`.
import fs from 'node:fs'
import readline from 'node:readline'
import { FeroError, fero } from '../../../server/index.ts'
import { HOSTS, PROJECT, byV } from './shared.ts'

const [me, actionsFile, answersFile, stateFile, paceArg] = process.argv.slice(2)
if (me === undefined || actionsFile === undefined || answersFile === undefined || stateFile === undefined) {
  console.error('usage: node client.ts <me> <actions.jsonl> <answers.jsonl> <state.json> [<pace ms>]')
  process.exit(2)
}
const pace = Number(paceArg ?? 25)
const actions = fs.readFileSync(actionsFile, 'utf8').split('\n').filter((l) => l.trim() !== '').map((l) => JSON.parse(l))

let link: Awaited<ReturnType<typeof fero.connect>> | undefined
process.on('SIGINT', () => { link?.close(); process.exit(0) })

link = await fero.connect(PROJECT)
const rooms = await fero('rooms', { hosts: HOSTS })
const members = await fero('members', { hosts: HOSTS })
const reads = await fero('reads', { hosts: HOSTS })
const feed = await fero('feed', { hosts: HOSTS })

type Msg = { from: string, text: string, v: string }
let feedRows: Record<string, { name: string, m: Record<string, Msg> }> = {}
let readRows: Record<string, { v: string, id: string | null }> = {}
let memberRows: Record<string, { room: string, client: string }> = {}
;(feed.data as any).connect((rows: any) => { feedRows = rows; tell() })
;(reads.data as any).connect((rows: any) => { readRows = rows; tell() })
;(members.data as any).connect((rows: any) => { memberRows = rows; tell() })

/** A room's message ids in the one agreed order. */
const order = (room: string): string[] => {
  const m = feedRows[room]?.m ?? {}
  return Object.keys(m).sort((a, b) => byV((m[a] as Msg).v, (m[b] as Msg).v))
}
const joined = (): string[] => Object.values(memberRows).filter((r) => r.client === me).map((r) => r.room).sort()
const unread = (): Record<string, number> => {
  const out: Record<string, number> = {}
  for (const room of joined()) {
    const mark = readRows[`${me}~${room}`]?.v ?? ''
    const m = feedRows[room]?.m ?? {}
    out[room] = Object.values(m).filter((x) => x.from !== me && byV(x.v, mark) > 0).length
  }
  return out
}
let said = ''
function tell (): void {
  const line = `unread ${JSON.stringify(unread())}`
  if (line !== said) { said = line; console.log(line) }
}

const out = fs.openSync(answersFile, 'w')
let t0 = 0
const answer = (a: Record<string, unknown>): void => { fs.writeSync(out, JSON.stringify({ ...a, ms: Math.round(performance.now() - t0) }) + '\n') }
const sleep = (ms: number): Promise<void> => new Promise((ok) => { setTimeout(ok, ms) })
const codeOf = (e: unknown): string => (e instanceof FeroError ? e.code : String(e))

/** A post. On `unknown` or `timeout` (it may have committed; fero does not send it again) it
 *  reads the room's row to learn: if the message is there, it was posted; if not after 3 s, it
 *  posts once more, with the same id (a second commit would only move it, never copy it). */
const post = async (room: string, id: string, text: string): Promise<{ v: string, was?: string }> => {
  const d = rooms.data as any
  try {
    return await d[room].post({ id, from: me, text })
  } catch (e) {
    const code = codeOf(e)
    if (code !== 'unknown' && code !== 'timeout') throw e
    const end = Date.now() + 3000
    while (Date.now() < end) {
      try { if (await d[room].msgs[id].get() !== undefined) break } catch { /* the read may fail too, mid-election */ }
      await sleep(100)
    }
    let there = false
    try { there = await d[room].msgs[id].get() !== undefined } catch { /* not known */ }
    if (!there) return { ...await d[room].post({ id, from: me, text }), was: `${code}, posted again` }
    // There: its version is in the feed, once the deriver has it.
    const until = Date.now() + 5000
    while (feedRows[room]?.m[id] === undefined && Date.now() < until) await sleep(50)
    return { v: (feedRows[room]?.m[id] as Msg | undefined)?.v ?? '', was: `${code}, found` }
  }
}

for (let i = 0; i < actions.length; i++) {
  const a = actions[i]
  t0 = performance.now()
  try {
    if (a.op === 'pause') { await sleep(a.ms); answer({ i, op: a.op, ok: true }); continue }
    if (a.op === 'make') {
      try {
        const ack = await rooms.set([a.room], { name: a.name, msgs: {} }, { if: { version: '10' } })
        answer({ i, op: a.op, room: a.room, ok: true, made: true, v: ack.version })
      } catch (e) {
        if (codeOf(e) !== 'conflict') throw e
        answer({ i, op: a.op, room: a.room, ok: true, made: false })   // someone made it first
      }
    } else if (a.op === 'join') {
      const ack = await members.set([`${a.room}~${me}`], { room: a.room, client: me })
      answer({ i, op: a.op, room: a.room, ok: true, v: ack.version })
    } else if (a.op === 'post') {
      answer({ i, op: a.op, room: a.room, id: a.id, ok: true, ...await post(a.room, a.id, a.text) })
    } else if (a.op === 'read') {
      const ids = order(a.room)
      const last = ids[ids.length - 1]
      const v = last === undefined ? '' : (feedRows[a.room]?.m[last] as Msg).v
      await reads.set([`${me}~${a.room}`], { v, id: last ?? null })
      answer({ i, op: a.op, room: a.room, ok: true, mark: v })
    } else {
      throw new Error(`no such action ${a.op}`)
    }
  } catch (e) {
    answer({ i, op: a.op, room: a.room, id: a.id, ok: false, code: codeOf(e) })
  }
  if (pace > 0) await sleep(pace)
}
fs.closeSync(out)
console.log(`finished ${actions.length}`)

readline.createInterface({ input: process.stdin }).on('line', (line) => {
  if (line.trim() !== 'dump') return
  const orders: Record<string, string[]> = {}
  for (const room of Object.keys(feedRows).sort()) orders[room] = order(room)
  fs.writeFileSync(stateFile, JSON.stringify({ me, orders, feed: feedRows, reads: readRows, members: memberRows, joined: joined(), unread: unread() }))
  console.log('dumped')
})
