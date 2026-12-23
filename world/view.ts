// The viewer and TEST-08's check (spec/RECORDER.md 2.10): one write of a kept trace printed hop by
// hop (follow.ts), or every write of it held to its hops. trace.ts reads the trace folder: its
// tapes, journals, run.txt and the seed's history.
//
//   node world/view.ts <trace> [--write <c>:<n> | --write s<k>:<n>] [--html <file>]
//       prints one write's hops; with no --write the first client write answered `done`, else
//       the first own write answered `done`. --html writes the same lines as one plain page.
//   node world/view.ts --check <trace>...
//       TEST-08's check on each trace: every write answered `done` found once and in time order.
//       A client write is held to the trace's own count (each `ok` line of its history must be
//       followed); an own write has no such count in a kept trace, so it is held to the runner's
//       count only by the test, in process (RECORDER 2.10). Ends `ok view: <n> traces, <w> writes`,
//       with `, <k> sealed on a lost tape end` when a real run's write passed by spec/DEBUGGER.md
//       4's rule 1, else `FAIL view <trace>: <text>`.
//   node world/view.ts --real <folder> [--write <k>/<E>/<link>:<n> | --write s<k>:<n>] [--html <file>]
//   node world/view.ts --check --real <folder>...
//       The same on a real run's dirs (spec/SHELL.md 2.9), made ready by `io`'s example `trace`,
//       which replays each life native and writes its two views. A real run has no world: no
//       history and no deriver's hops, so a write is followed from its ask's arrival to the `DELTA`
//       leaving (RECORDER 2.10), a client's write named by the link its first copy came on; across
//       servers the check's order is bounded by the next Tick.

import { writeFileSync } from 'node:fs'
import path from 'node:path'
import type { Parts } from '../client/src/codec/version.ts'
import { type Path, follow, page, text, versionOf } from './follow.ts'
import { type Answered, type Arrival, type At, type Batch, type Trace, type Write, LOCAL, pos, readFolder, readReal, whereOf } from './trace.ts'
import { ROOT, Sim, loadModule, modulePath } from './wasm.ts'

/** For each group and term, the threads that sealed a batch of it, each `<server>/<life>/<thread>` (spec/DEBUGGER.md 4, rule 1). */
const sealers = new WeakMap<Trace, Map<string, Set<string>>>()
export const sealersOf = (tr: Trace): Map<string, Set<string>> => {
  let m = sealers.get(tr)
  if (m !== undefined) return m
  m = new Map()
  for (const bs of tr.seals.values()) {
    for (const b of bs) {
      const gt = `${b.group}/${b.term}`
      if (!m.has(gt)) m.set(gt, new Set())
      m.get(gt)?.add(`${b.s}/${b.l}/${b.k}`)
    }
  }
  sealers.set(tr, m)
  return m
}
/** For each thread and group, the highest index at which a batch it sealed was committed. */
const tops = new WeakMap<Trace, Map<string, number>>()
const topsOf = (tr: Trace): Map<string, number> => {
  let m = tops.get(tr)
  if (m !== undefined) return m
  const at = new Map<string, number>()
  for (const bs of tr.applies.values()) for (const b of bs) at.set(`${b.group}|${b.key}`, Math.max(b.index, at.get(`${b.group}|${b.key}`) ?? -1))
  m = new Map()
  for (const bs of tr.seals.values()) {
    for (const b of bs) {
      const i = at.get(`${b.group}|${b.key}`)
      const k = `${b.s}/${b.l}/${b.k}/${b.group}`
      if (i !== undefined && i > (m.get(k) ?? -1)) m.set(k, i)
    }
  }
  tops.set(tr, m)
  return m
}
/** A committed write's seal lost with the end of its term's leader's tape (spec/DEBUGGER.md 4, rule 1). */
export interface SealLost { readonly s: number, readonly l: number, readonly k: number, readonly group: string, readonly term: number }
/**
 * Rule 1: no tape holds the committed batch's seal; one life sealed another batch of its group in
 * its term, so led it; and the tape of that life's thread, the group's, holds no seal of the group
 * committed at a later index, since a leader seals in index order; and, on a real run, that tape
 * lost its end. Else null.
 */
export const sealLost = (tr: Trace, path: Path): SealLost | null => {
  const p = path.placed[0]
  if (p === undefined || path.seals.some((b) => b.key === p.key)) return null
  const term = tr.applies.get(`${p.group}/${p.index}`)?.find((b) => b.key === p.key)?.term
  const led = [...(sealersOf(tr).get(`${p.group}/${term}`) ?? [])]
  if (term === undefined || led.length !== 1) return null
  const [s, l, k] = (led[0] as string).split('/').map(Number) as [number, number, number]
  if ((topsOf(tr).get(`${s}/${l}/${k}/${p.group}`) ?? -1) > p.index) return null
  if (tr.real && !tr.lostEnd({ s, l, k })) return null
  return { s, l, k, group: p.group, term }
}
/** What TEST-08's check counts over a trace, so it cannot pass by reading nothing. */
export interface Counts { done: number, own: number, lease: number, forwards: number, shared: number, delta: number, lost: number, hands: number, parts: number }
/**
 * TEST-08's check on one write answered `done` (2.10): its input, its sealed batch, its record, its
 * answer, each once, and its hops in time order. Gives the first check it fails, or null.
 */
export const check = (tr: Trace, path: Path): string | null => {
  const { w } = path
  const p = path.placed[0]
  const red = (what: string): string => `${w.label}: ${what}`
  const latest = path.latest
  if (latest === null) return red('its input: no copy arrived')
  const latestCopies = path.arrivals.filter((a) => a.via !== 'member' && a.copy === latest.copy)
  if (latestCopies.length !== 1) return red(`its input: its latest copy, ${latest.copy}, arrived ${latestCopies.length} times`)
  // On a real run, a seal a hard kill's lost buffer held passes by rule 1 alone (spec/DEBUGGER.md 4).
  const lost = tr.real ? sealLost(tr, path) : null
  if (path.seals.length === 0 && lost === null) return red('its ask: no batch proposed holds it')
  if (p === undefined) return red('its record: none committed')
  const committed = path.seals.filter((b) => b.key === p.key)
  if (lost === null && committed.length !== 1) return red(`its ask: ${committed.length} of its sealed batches are the one committed`)
  if (lost !== null && path.appended !== null) return red(`on the leader's disk: an appended fact on ${whereOf(path.appended)}, but no seal on any tape`)
  if (lost !== null && path.applies.some((x) => x.s === lost.s && x.l === lost.l)) return red(`its record: applied on ${whereOf(lost)}, whose tape lost its seal`)
  if (path.placed.length !== 1) return red(`its record: ${path.placed.length} committed, at ${path.placed.map(pos).join(', ')}`)
  if (latest.makes !== null && p.seqs.length !== latest.makes) return red(`its record: ${p.seqs.length} in one batch, the last at ${pos(p)}, and its ask makes ${latest.makes}`)
  if (p.seqs.some((q, i) => i > 0 && q !== (p.seqs[i - 1] as number) + 1)) return red(`its records: at ${p.seqs.map((q) => `${p.slot}:${q}`).join(', ')}, not one after another`)
  // A merge or a room write writes each field or row once: one named twice is an ask judged twice.
  if (latest.makes === null && p.twice !== null) return red(`its records: two of its ${p.seqs.length} name ${p.twice}`)
  if (path.applies.some((b) => b.key !== p.key)) return red(`its record: index ${p.index} of group ${p.group} holds other bytes on another copy`)
  const off = path.carried.find((c) => !p.seqs.includes(c.seq) || c.epoch !== p.epoch)
  if (off !== undefined) return red(`its record: a DELTA on ${whereOf(off)} link ${off.link} carries it at ${pos(off)} epoch ${off.epoch}, not ${pos(p)} epoch ${p.epoch}`)
  if (path.answers.length !== 1) return red(`its answer: ${path.answers.length} found to ask ${latest.ask} on link ${latest.link} of ${whereOf(latest)}`)
  const answer = path.answers[0] as Answered
  // A copy's ask and its `ANSWER` are one thread's; an own ask's answer is in the main thread's take, thread 0's.
  if (answer.k !== (latest.link >= LOCAL ? 0 : latest.k)) return red(`its answer: on ${whereOf(answer)}, but its latest copy came to ${whereOf(latest)}`)
  if (answer.code !== 0) return red(`its answer: code ${answer.code}, not done`)
  // A remove of nothing is told the row's version as it stood; a room write that changed nothing, its record's (spec/SURFACE.md 5.9).
  const stood = p.nothing && latest.makes !== null
  const names = (v: Parts | null | undefined): boolean => v !== null && v !== undefined && v.epoch === p.epoch && (stood ? v.seq < p.seq : v.seq === p.seq)
  if (!names(answer.version)) return red(`its answer: version ${answer.version === null ? 'none' : `${answer.version.epoch}.${answer.version.seq}`}, not its record's ${p.epoch}.${p.seq} (${pos(p)})`)
  const told = versionOf(w.told)
  if (w.process !== null && !names(told)) return red(`its history line: version ${told === null ? 'none' : `${told.epoch}.${told.seq}`}, not its record's ${p.epoch}.${p.seq} (${pos(p)})`)
  // Where a picture holds it, its rows are there as the log has them at the picture's place.
  const wrong = path.second.find((x) => x.wrong !== null)?.wrong ?? null
  if (wrong !== null) return red(`its picture: ${wrong}`)
  // In time order: in a real run, a hop by the first Tick after it (`upper`).
  const order = (what: string, a: number, b: number): string | null => (a <= b ? null : red(`out of time order: ${what} (${a} ms after ${b} ms)`))
  const before = (what: string, a: At, b: At): string | null => order(what, a.t, tr.upper(b))
  const firstArrival = path.arrivals[0] as Arrival
  // With its seal lost, the hops that follow the seal on the lost tape are not checked against it.
  const seal = committed[0]
  const firstApplies = new Map<number, Batch>()
  for (const x of path.applies) if (!firstApplies.has(x.s)) firstApplies.set(x.s, x)
  const checks: (string | null)[] = [
    tr.real ? null : order('the call before its first arrival', w.invoked, tr.upper(firstArrival)),
    seal === undefined ? null : path.arrivals.some((a) => a.s === seal.s && a.l === seal.l && a.k === seal.k && a.n <= seal.n) ? null : red(`out of time order: no copy arrived on ${whereOf(seal)} before its seal`),
    seal === undefined ? null : path.appended === null ? red('on the leader\'s disk: no appended fact for its index on the sealing server') : before('its seal before the leader\'s appended', seal, path.appended),
    ...(seal === undefined ? [] : [...firstApplies.values()].map((x) => before(`its seal before server ${x.s}'s apply`, seal, x))),
    before('its latest copy before its answer', latest, answer),
    seal === undefined ? null : before('its seal before its answer', seal, answer),
    w.told === null ? null : order('its answer before its history line', answer.t, w.told.at),
    ...path.carried.map((c) => (path.applies.some((x) => x.s === c.s && x.l === c.l && x.k === c.k && x.n <= c.n) ? null : red(`out of time order: a DELTA on ${whereOf(c)} before that ${tr.several ? 'thread' : 'life'} applied it`))),
    ...path.second.map((x) => (x.hit === null || x.callback === null ? null : order(`${x.who}'s ${x.picture ? 'picture' : 'DELTA'} before its callback`, x.hit.t, x.callback.at))),
  ]
  return checks.find((c) => c !== null) ?? null
}
/** Whether a write was answered `done`: a client's by its history, an own write by its latest copy's answer. */
export const isDone = (tr: Trace, path: Path): boolean => (path.w.process === null ? path.answers.some((a) => a.code === 0) : path.w.told?.type === 'ok')
/** TEST-08's check over one trace: the first red, and the counts. */
export const checkTrace = (tr: Trace): { red: string | null, counts: Counts } => {
  const counts: Counts = { done: 0, own: 0, lease: 0, forwards: 0, shared: 0, delta: 0, lost: 0, hands: 0, parts: 0 }
  if (!tr.real && tr.lines === null) return { red: `view ${tr.folder}: no history in the trace`, counts }
  if (tr.gaps.length > 0) return { red: `view ${tr.folder}: ${tr.gaps[0]}`, counts }
  // A DELTA or picture whose SUB is not found is red, not passed over with resource 0.
  const orphan = tr.orphans()[0]
  if (orphan !== undefined) return { red: `view ${tr.folder}: its DELTA's SUB: ${orphan}`, counts }
  // What the threads of a life had between them: a hand-off or an ask lost there is red, whatever the writes say.
  const between = tr.threads()
  counts.hands = between.hands
  counts.parts = between.parts
  if (between.red !== null) return { red: `view ${tr.folder}: ${between.red}`, counts }
  for (const w of tr.writes()) {
    const path = follow(tr, w)
    if (!isDone(tr, path)) continue
    counts.done++
    if (w.process === null && w.link === undefined) counts.own++
    if (w.lease === true) counts.lease++
    if (path.forwards.length > 0) counts.forwards++
    const l = path.latest
    if (l !== null && tr.shared(l)) counts.shared++
    if (path.second.some((x) => x.hit !== null && !x.picture)) counts.delta++
    const red = check(tr, path)
    if (red !== null) return { red: `view ${tr.folder}: ${red}`, counts }
    if (tr.real && sealLost(tr, path) !== null) counts.lost++
  }
  // The trace's own count: each client write its history shows answered `ok` is one followed. A
  // real run has no history: its test holds the count to the writers' own (pick 6).
  if (tr.lines === null) return { red: null, counts }
  const told = tr.lines.filter((x) => x.type === 'ok' && (x.f === 'write' || x.f === 'cas') && typeof x.stream === 'string').length
  if (told !== counts.done - counts.own) return { red: `view ${tr.folder}: its history count: ${told} client writes answered done in the history, ${counts.done - counts.own} followed`, counts }
  return { red: null, counts }
}
/** Picks the write `--write` names, or the default. */
export const pick = (tr: Trace, which: string | null): Write => {
  const ws = tr.writes()
  if (which === null) {
    const done = ws.filter((w) => w.process !== null && w.told?.type === 'ok').sort((a, b) => (a.told?.at ?? 0) - (b.told?.at ?? 0))[0]
    const linked = ws.filter((w) => w.link !== undefined).find((w) => isDone(tr, follow(tr, w)))
    const own = ws.find((w) => w.process === null && w.link === undefined && isDone(tr, follow(tr, w)))
    const w = done ?? linked ?? own
    if (w === undefined) throw new Error(`view ${tr.folder}: no write answered done`)
    return w
  }
  const r = /^(\d+)\/(\d+)\/(\d+):(\d+)$/.exec(which)
  if (r !== null) {
    const who = `server ${r[1]} life ${r[2]} link ${r[3]}`
    const w = ws.filter((x) => x.who === who)[Number(r[4]) - 1]
    if (w === undefined) throw new Error(`view ${tr.folder}: ${who} has no write ${r[4]}`)
    return w
  }
  const m = /^(s?)(\d+):(\d+)$/.exec(which)
  if (m === null) throw new Error('--write is <client endpoint>:<n>, s<server>:<n>, or on a real run <server>/<life>/<link>:<n>, n from 1')
  const who = `${m[1] === 's' ? 'server' : 'client'} ${m[2]}`
  const w = ws.filter((x) => x.who === who)[Number(m[3]) - 1]
  if (w === undefined) throw new Error(`view ${tr.folder}: ${who} has no write ${m[3]}`)
  return w
}
export const main = (argv: readonly string[]): number => {
  // The WASM build is loaded only for a world's trace: a real run's views are on disk.
  let sim: Sim | null = null
  const real = argv.includes('--real')
  const args = argv.filter((a) => a !== '--real')
  const read = (f: string): Trace => (real ? readReal(f) : readFolder((sim ??= new Sim(loadModule(modulePath()))), f))
  if (args[0] === '--check') {
    const folders = args.slice(1)
    if (folders.length === 0) {
      console.log('world/view.ts: --check names trace folders')
      return 2
    }
    let writes = 0, lost = 0
    for (const f of folders) {
      const r = checkTrace(read(f))
      if (r.red !== null) {
        console.log(`FAIL ${r.red}`)
        return 1
      }
      console.log(`view ${f}: ${r.counts.done} writes done (${r.counts.own} own), each found once and in time order; ${r.counts.forwards} forwarded, ${r.counts.shared} with an ask number another link carried, ${r.counts.delta} in another client's DELTA${r.counts.hands === 0 ? '' : `; ${r.counts.hands} hand-offs paired, ${r.counts.parts} frames taken in part`}${r.counts.lost === 0 ? '' : `; ${r.counts.lost} sealed on a lost tape end`}`)
      writes += r.counts.done
      lost += r.counts.lost
    }
    console.log(`ok view: ${folders.length} traces, ${writes} writes${lost === 0 ? '' : `, ${lost} sealed on a lost tape end`}`)
    return 0
  }
  let folder: string | null = null, which: string | null = null, html: string | null = null
  for (let k = 0; k < args.length; k++) {
    const a = args[k]
    if (a === '--write' || a === '--html') {
      const v = args[++k]
      if (v === undefined) {
        console.log(`world/view.ts: ${a} needs a value`)
        return 2
      }
      if (a === '--write') which = v
      else html = v
    } else if (folder === null && a !== undefined) folder = a
    else {
      console.log(`world/view.ts: what is ${a}?`)
      return 2
    }
  }
  if (folder === null) {
    console.log('world/view.ts <trace> [--write <c>:<n> | --write s<k>:<n>] [--html <file>], or --check <trace>...')
    console.log('with --real, <trace> is a real run\'s folder from io\'s example trace, and --write also takes <server>/<life>/<link>:<n>')
    console.log('--check holds each client write the history shows done to the trace\'s own count; own writes are held to the runner\'s count only in the test')
    return 2
  }
  const tr = read(folder)
  const lines = text(tr, follow(tr, pick(tr, which)))
  for (const l of lines) console.log(l)
  if (html !== null) writeFileSync(html, page(lines))
  return 0
}
if (process.argv[1] !== undefined && path.resolve(process.argv[1]) === path.resolve(ROOT, 'world', 'view.ts')) {
  process.exitCode = main(process.argv.slice(2))
}
