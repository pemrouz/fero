// One write followed through a trace, hop by hop, each hop found by an identity and never by time
// (spec/RECORDER.md 2.10).
//
// The hops: the call (the client's `invoke` line, or the hand-in of a server's own ask); each copy
// of its ask arriving (a frame on a client's link, a forward on a member's link, or the hand-in);
// each batch proposed that holds it (sealed); the leader's own entry at its index; each copy's
// commit and apply of that index (read from the sent view: what Node's copies did, since no tape
// holds a Raft fact, spec/SHELL.md 5.1); the `ANSWER` on its latest copy's link to that copy's ask
// number, then the history's `ok`; each other client's `DELTA` (or picture) and callback; and,
// where a deriver runs, its take, its marked write, that write's record and its answer. A write is
// named by its resource, stream, slot and number.

import path from 'node:path'
import { PARTITION, WHOLE } from '../client/src/codec/flow.ts'
import { type Parts, readVersionText } from '../client/src/codec/version.ts'
import {
  type Answered, type Arrival, type Batch, type Carried, type Fact, type Line, type Picture, type Placed,
  type Subscription, type Trace, type Write, EPOCH, LOCAL, SPLIT, atOrPast, firstBy, hex16, pos, push, whereOf,
} from './trace.ts'
import { type RunInfo, CONFIG } from './wasm.ts'

/** What a write came to: every hop found, for the lines and for TEST-08's check. */
export interface Path {
  readonly w: Write
  readonly arrivals: Arrival[]
  /** The copy the answer goes to: its highest copy number, on a client's link or a hand-in. */
  readonly latest: Arrival | null
  readonly seals: Batch[]
  /** The committed record, each index once. */
  readonly placed: Placed[]
  readonly applies: Batch[]
  readonly appended: Fact | null
  readonly commits: Fact[]
  readonly answers: Answered[]
  /** Each forward and the answer to it. */
  readonly forwards: { a: Arrival, answers: Answered[] }[]
  readonly carried: Carried[]
  /** Hop 8: each other client (a world's by its process, a real run's by its link) with a `SUB` on the slot. */
  readonly second: { who: string, why: string | null, sub: Subscription | null, hit: Carried | null, picture: boolean, wrong: string | null, callback: Line | null }[]
  readonly deriver: string[] | Hop[]
}
/** One line of the viewer: world time, process, what happened, position. */
export interface Hop { readonly t: number | null, readonly who: string, readonly what: string, readonly pos: string }
/** Follows one write through the trace. */
export const follow = (tr: Trace, w: Write): Path => {
  const arrivals = [...(tr.arrivals.get(w.id) ?? [])].sort((a, b) => a.t - b.t || a.s - b.s)
  const direct = arrivals.filter((a) => a.via !== 'member')
  const top = Math.max(-1, ...direct.map((a) => a.copy))
  const latest = direct.find((a) => a.copy === top) ?? null
  const placed = [...new Map((tr.placed.get(w.id) ?? []).map((p) => [`${p.group}/${p.index}`, p])).values()]
  const p = placed[0]
  const applies = p === undefined ? [] : (tr.applies.get(`${p.group}/${p.index}`) ?? [])
  const seals = (tr.seals.get(w.id) ?? []).map((b) => (p !== undefined && b.key === p.key ? { ...b, index: p.index } : b))
  const sealed = seals.find((b) => p !== undefined && b.key === p.key)
  const appended = sealed === undefined ? null : tr.appendedOf(sealed)
  const commits: Fact[] = []
  if (p !== undefined) {
    for (const a of applies) {
      if (commits.some((c) => c.s === a.s && c.l === a.l)) continue
      // A commit and its apply come in one input.
      const c = tr.commitOf(a)
      if (c !== null) commits.push(c)
    }
  }
  const answers = latest === null ? [] : [...tr.answersTo(latest)]
  const forwards = arrivals.filter((a) => a.via === 'member').map((a) => ({ a, answers: [...tr.answersTo(a)] }))
  const carried = tr.carried.get(w.id) ?? []
  return { w, arrivals, latest, seals, placed, applies, appended, commits, answers, forwards, carried, second: tr.real ? secondReal(tr, arrivals, p) : second(tr, w, p), deriver: tr.real ? [] : deriver(tr, w, p) }
}
/** Hop 8: each client but the writer, its `SUB` on the slot, the `DELTA` or picture that holds the write, its callback. */
export const second = (tr: Trace, w: Write, p: Placed | undefined): Path['second'] => {
  if (tr.lines === null) return []
  const out: Path['second'] = []
  for (const [process, resources] of tr.processes()) {
    if (process === w.process) continue
    const covers = p === undefined ? [] : (resources.get(p.resource) ?? []).filter((sb) => covering(sb, p))
    if (p === undefined || covers.length === 0) {
      out.push({ who: `client ${process}`, why: p === undefined ? 'the write has no record' : 'no SUB of the resource on the slot', sub: null, hit: null, picture: false, wrong: null, callback: null })
      continue
    }
    const found = held(tr, w.id, p, covers)
    const callback = resources.size > 1 ? null : tr.lines.find((x) => x.type === 'commit' && x.process === process && (x.positions ?? []).some((q) => q.slot === p.slot && atOrPast(q, p))) ?? null
    out.push({ who: `client ${process}`, why: resources.size > 1 ? 'its callbacks cannot be told apart: a commit line names no resource' : null, sub: found?.sub ?? covers[0] ?? null, hit: found?.hit ?? null, picture: found?.picture ?? false, wrong: found?.wrong ?? null, callback })
  }
  return out
}
/** What a `SUB` was sent that holds a write: a `DELTA`, or a picture and what it says of the write's rows that the log does not. */
interface Held { readonly sub: Subscription, readonly hit: Carried, readonly picture: boolean, readonly wrong: string | null }
/** What picture `c` holds of the rows the write at `p` named that the committed records up to its place do not say; null when nothing. */
const wrongIn = (tr: Trace, p: Placed, c: Picture): string | null => {
  const place = c.place.get(p.slot) as Parts
  for (const row of p.rows) {
    const [has, log] = [c.rows.get(row), tr.rowAt(p.resource, row, place.seq)]
    if (log === null ? has === undefined : has?.seq === log && has.epoch === EPOCH) continue
    return `one on ${whereOf(c)} link ${c.link}, sub ${c.sub}, at ${p.slot}:${place.seq}, holds ${has === undefined ? `no row ${row}` : `row ${row} at ${has.epoch}.${has.seq}`}, and the log has it ${log === null ? 'removed' : `at ${EPOCH}.${log}`}`
  }
  return null
}
/** Of `SUB`s that cover the record at `p`, the first `DELTA` or picture that holds write `id`. */
const held = (tr: Trace, id: string, p: Placed, covers: readonly Subscription[]): Held | null => {
  let found: Held | null = null
  for (const sb of covers) {
    const on = (c: Carried): boolean => c.s === sb.s && c.l === sb.l && c.k === sb.k && c.link === sb.link && c.sub === sb.sub
    const d = firstBy(tr.carried.get(id)?.filter(on) ?? [])
    const pic = tr.pictureOf(sb, p)
    const hit = d !== undefined && (pic === undefined || d.t <= pic.t)
      ? { hit: d, picture: false, wrong: null }
      : pic !== undefined ? { hit: { s: pic.s, l: pic.l, k: pic.k, n: pic.n, e: pic.e, t: pic.t, link: pic.link, sub: pic.sub, slot: p.slot, ...pic.place.get(p.slot) as Parts, resource: pic.resource }, picture: true, wrong: wrongIn(tr, p, pic) } : null
    if (hit !== null && (found === null || hit.hit.t < found.hit.t)) found = { sub: sb, ...hit }
  }
  return found
}
/** Whether `SUB` `sb` covers the record at `p`: its resource, and its group or its own partition, not another's on the same slot. */
const covering = (sb: Subscription, p: Placed): boolean => sb.resource === p.resource && ((sb.selector === WHOLE && sb.group === (p.slot < SPLIT ? 0 : 1)) || (sb.selector === PARTITION && sb.part === p.part))
/**
 * Hop 8 on a real run (spec/SHELL.md 2.9): each client link of any server life, but the links the
 * write's copies came on, with a `SUB` that covers its slot, and the `DELTA` or picture that holds
 * the write there. A real run has no callback.
 */
const secondReal = (tr: Trace, arrivals: readonly Arrival[], p: Placed | undefined): Path['second'] => {
  if (p === undefined) return []
  const mine = new Set(arrivals.filter((a) => a.via === 'client').map((a) => `${a.s}/${a.l}/${a.link}`))
  const links = new Map<string, Subscription[]>()
  for (const sb of tr.subsOf(p.resource)) {
    const k = `${sb.s}/${sb.l}/${sb.link}`
    if (sb.selector !== 3 && tr.roles.get(k) === 'client' && !mine.has(k) && covering(sb, p)) push(links, k, sb)
  }
  return [...links].map(([k, covers]) => {
    const found = held(tr, arrivals[0]?.id ?? '', p, covers)
    const [s, l, link] = k.split('/')
    return { who: `server ${s} life ${l} link ${link}`, why: null, sub: found?.sub ?? covers[0] ?? null, hit: found?.hit ?? null, picture: found?.picture ?? false, wrong: found?.wrong ?? null, callback: null }
  })
}
/** Hop 9: the deriver's take of the write's batch, its marked write, that write's record and its answer. */
const deriver = (tr: Trace, w: Write, p: Placed | undefined): string[] | Hop[] => {
  const run = tr.run as RunInfo
  const ds = CONFIG[run.config].derivers
  if (ds.length === 0) return [`no deriver: ${run.config} runs none`]
  const name = p === undefined ? null : tr.names.get(p.resource) ?? null
  if (p === undefined) return ['the write has no record']
  if (name !== 'orders') return [`the write is to ${name ?? p.resource}, not the deriver's source`]
  const hops: Hop[] = []
  for (const d of ds) {
    const take = tr.takes[d]?.get(p.key)
    hops.push(take === undefined ? { t: null, who: `server ${d}`, what: 'the deriver takes it: none', pos: '-' } : { t: take.t, who: whereOf(take), what: `the deriver takes its batch (a kind 1 item, input ${take.n})`, pos: pos(p) })
    const marks = tr.marksOf(d, p)
    const mark = firstBy(marks)
    if (mark === undefined) {
      hops.push({ t: null, who: `server ${d}`, what: 'its marked write: none', pos: '-' })
      continue
    }
    hops.push({ t: mark.t, who: whereOf(mark), what: `its marked write goes down: ask ${mark.ask} copy ${mark.copy}, mark ${mark.id.split('/')[3]} (${marks.length} sends)`, pos: '-' })
    const rec = tr.placed.get(mark.id)?.[0]
    const applied = rec === undefined ? undefined : firstBy(tr.applies.get(`${rec.group}/${rec.index}`) ?? [])
    hops.push(rec === undefined || applied === undefined ? { t: null, who: '-', what: 'its record: none', pos: '-' } : { t: applied.t, who: whereOf(applied), what: `its record in ${tr.names.get(rec.resource) ?? rec.resource}, group ${rec.group.split(':')[1]} index ${rec.index}, first applied here`, pos: pos(rec) })
    const answer = firstBy(marks.flatMap((m) => tr.answersTo(m)).filter((x) => x.code === 0))
    hops.push(answer === undefined ? { t: null, who: `server ${d}`, what: 'its answer: none done', pos: '-' } : { t: answer.t, who: whereOf(answer), what: 'its answer: done (a kind 9 item)', pos: pos(answer.version === null ? null : { slot: rec?.slot ?? 0, seq: answer.version.seq }) })
  }
  return hops
}
export const versionOf = (x: Line | null): Parts | null => (x === null || x.type !== 'ok' || typeof x.version !== 'string' ? null : readVersionText(x.version))
/** The lines of one write's path, in 2.10's order. */
export const hops = (tr: Trace, path: Path): Hop[] => {
  const { w } = path
  const p = path.placed[0]
  const out: Hop[] = []
  const where = whereOf
  // A real run has no call line: it begins at the ask's arrival (RECORDER 2.10).
  if (!tr.real) out.push({ t: w.invoked, who: w.who, what: w.process === null ? 'the call: an own ask in a hand-in' : 'the call (its invoke line)', pos: '-' })
  for (const a of path.arrivals) {
    const how = a.via === 'client' ? `arrives on link ${a.link} (a client's)` : a.via === 'member' ? `forwarded on link ${a.link} (a member's)` : 'goes down in a hand-in'
    out.push({ t: a.t, who: where(a), what: `the ask ${how}: ask ${a.ask}, copy ${a.copy}, input ${a.n}`, pos: '-' })
  }
  if (path.arrivals.length === 0) out.push({ t: null, who: '-', what: 'the ask arrives: none', pos: '-' })
  for (const b of path.seals) out.push({ t: b.t, who: where(b), what: `judged and sealed in a batch of group ${b.group.split(':')[1]}${p !== undefined && b.key === p.key ? `, committed at index ${p.index}` : ': no copy applied it'}`, pos: p !== undefined && b.key === p.key ? pos(p) : '-' })
  if (path.seals.length === 0) out.push({ t: null, who: '-', what: 'judged and sealed: none', pos: '-' })
  const a = path.appended
  out.push(a === null ? { t: null, who: '-', what: 'on the leader\'s disk: none', pos: '-' } : { t: a.t, who: where(a), what: `on the leader's disk: appended at index ${a.index}`, pos: pos(p) })
  const first = new Map<number, Batch>()
  for (const x of path.applies) if (!first.has(x.s)) first.set(x.s, x)
  for (const [s, x] of [...first].sort((m, n) => m[1].t - n[1].t || m[0] - n[0])) {
    const c = path.commits.find((f) => f.s === s && f.l === x.l)
    if (c !== undefined) out.push({ t: c.t, who: where(c), what: `committed: a commit fact at index ${c.index}`, pos: pos(p) })
    const again = path.applies.filter((y) => y.s === s).length - 1
    out.push({ t: x.t, who: where(x), what: `folded: applied at index ${x.index}${again > 0 ? ` (and ${again} more times in later lives)` : ''}`, pos: pos(p) })
  }
  if (path.applies.length === 0) out.push({ t: null, who: '-', what: 'committed and folded: none', pos: '-' })
  for (const f of path.forwards) for (const x of f.answers) out.push({ t: x.t, who: where(x), what: `the leader answers the forward on link ${x.link}: code ${x.code}`, pos: pos(x.version === null ? null : { slot: w.slot, seq: x.version.seq }) })
  for (const x of path.answers) out.push({ t: x.t, who: where(x), what: `the answer: ${x.link >= LOCAL ? `a kind 9 item on local link ${x.link - LOCAL}` : `an ANSWER on link ${x.link}`} to ask ${x.ask}, code ${x.code}`, pos: pos(x.version === null ? null : { slot: w.slot, seq: x.version.seq }) })
  if (path.answers.length === 0) out.push({ t: null, who: '-', what: 'the answer: none', pos: '-' })
  if (w.process !== null) {
    const v = versionOf(w.told)
    out.push(tr.lines === null ? { t: null, who: w.who, what: 'no history in the trace (the Rust stand-in clients)', pos: '-' } : w.told === null ? { t: null, who: w.who, what: 'told: none', pos: '-' } : { t: w.told.at, who: w.who, what: `told ${w.told.type}${w.told.type === 'ok' ? '' : ` ${String(w.told.value)}`} (its history line)`, pos: pos(v === null ? null : { slot: w.slot, seq: v.seq }) })
  }
  if (tr.real) {
    if (path.second.length === 0) out.push({ t: null, who: '-', what: 'the second client: no client link but the writer\'s has a SUB of the resource on the slot', pos: '-' })
  } else if (tr.lines === null) out.push({ t: null, who: '-', what: 'the second client: no history in the trace (the Rust stand-in clients)', pos: '-' })
  else if (path.second.length === 0 || path.second.every((x) => x.sub === null)) out.push({ t: null, who: '-', what: 'the second client: no client but the writer has a SUB of the resource on the slot', pos: '-' })
  for (const x of path.second) {
    if (x.sub === null) continue
    const sb = x.sub
    out.push(x.hit === null ? { t: null, who: x.who, what: `its SUB ${sb.sub} on server ${sb.s} life ${sb.l} link ${sb.link}: no DELTA or picture holds it`, pos: '-' } : { t: x.hit.t, who: where(x.hit), what: `${x.picture ? 'a picture' : 'a DELTA'} ${tr.real ? 'leaves' : `to ${x.who}`} on link ${x.hit.link}, sub ${x.hit.sub}`, pos: pos(x.hit) })
    if (tr.real) continue
    if (x.why !== null) out.push({ t: null, who: x.who, what: x.why, pos: '-' })
    else out.push(x.callback === null ? { t: null, who: x.who, what: 'its callback: none', pos: '-' } : { t: x.callback.at, who: x.who, what: 'its callback (a commit line)', pos: pos(x.callback.positions?.find((q) => q.slot === w.slot)) })
  }
  for (const d of path.deriver) out.push(typeof d === 'string' ? { t: null, who: '-', what: d, pos: '-' } : d)
  return out
}
/** The viewer's text: a head line, then a line a hop. */
export const text = (tr: Trace, path: Path): string[] => {
  const { w } = path
  const said = tr.run === null ? `a real run of ${tr.servers} servers, from the ask's arrival to the DELTA leaving` : `config ${tr.run.config} seed ${tr.run.seed}`
  const head = [`view ${tr.folder}: ${said}`, `the write: ${w.label}, attempt ${hex16(w.stream)} slot ${w.slot} number ${w.number}`]
  for (const g of tr.gaps) head.push(`gap: ${g}`)
  for (const e of tr.ends) head.push(`a lost end: ${e}`)
  // A place on a thread that is not thread 0 is longer to say.
  const wide = tr.several ? 24 : 16
  return [...head, ...hops(tr, path).map((h) => {
    const t = h.t === null ? '     -' : String(h.t).padStart(6)
    const d = h.t === null ? '    -' : `+${h.t - w.invoked}`.padStart(5)
    return `${t} ms ${d} ms  ${h.who.padEnd(wide)}  ${h.what}  ${h.pos}`
  })]
}
/** The same lines as one plain page: HTML-escaped, its style inline, no script, no outside file. */
export const page = (lines: readonly string[]): string => {
  const esc = (s: string): string => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;')
  return `<!DOCTYPE html>\n<html><head><meta charset="utf-8"><title>${esc(lines[0] ?? 'view')}</title>\n<style>body{font:14px monospace;margin:2em}pre{white-space:pre}</style></head>\n<body><pre>\n${lines.map(esc).join('\n')}\n</pre></body></html>\n`
}
