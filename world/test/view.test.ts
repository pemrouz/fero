// TEST-08's test (spec/RECORDER.md 2.10): world/view.ts. On `base` seeds 1, 2 and 3, every write
// answered `done`, a client's or a server's own, is found once and in time order: its input, its
// ask in one sealed batch, its record at one position on every copy and in every DELTA, and its
// answer at that position; and every write the runner saw told done is one the viewer checked. What
// the seeds must show is counted, so the test cannot pass by reading nothing. The check's rows:
// each fault planted in what the viewer found is red by its name, RP10's join by the ask number
// alone among them. Hop 9 on `derive` seed 1; the lines, the page and the command. Each
// (spec/SHELL.md 2.15) runs under `group`, the runner's own setting, a tape a kernel thread,
// and what must hold under both under `one` beside it; and what a life's threads had between them,
// an ask of a frame taken in part and a hand-off, each red by name when a side of it is taken away.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { readArgs } from '../options.ts'
import { Runner } from '../runner.ts'
import { HEADER, type SeedTrace, TAPE, events, writeTrace } from '../tape.ts'
import { type Hop, type Path, follow, hops, page, text } from '../follow.ts'
import { frameEvent, messagesOf } from '../../debug/frames.ts'
import { type At, type Source, Trace, readReal, whereOf, worldSource } from '../trace.ts'
import { type Counts, check, checkTrace, isDone, pick, sealLost } from '../view.ts'
import { lostOf } from '../debug.ts'
import { ROOT, Sim, THREADS, type Threads, loadModule, modulePath } from '../wasm.ts'
import { readAsk } from '../../client/src/codec/ask.ts'
import { ASK, HEAD, MESSAGE_HEAD, PING, beginFrame, beginMessage, endMessage, sealFrame } from '../../client/src/codec/frame.ts'
import { Writer } from '../../client/src/codec/num.ts'
import { crc32, crcUpdate } from '../../client/src/codec/crc.ts'
import { versionText } from '../../client/src/codec/version.ts'

const wasm = modulePath()
const module = loadModule(wasm)
/** TEST-08's seeds: the first three of gate 16, taken before any run (2.10). */
const SEEDS = [1, 2, 3]

/** A fresh folder of the system's temporary folder, removed after the test. */
const scratch = (t: { after: (f: () => void) => void }): string => {
  const at = mkdtempSync(path.join(os.tmpdir(), 'fero-view-test-'))
  t.after(() => { rmSync(at, { recursive: true, force: true }) })
  return at
}

/** A runner that keeps its traces in a scratch folder, with `threads` kernel threads a server. */
const runner = (t: { after: (f: () => void) => void }, threads: Threads = 'group', dir = scratch(t)): Runner => new Runner(module, readArgs(['--keep', dir, '--threads', threads], {}))

/** Runs one seed with its history kept beside its tapes, and reads it as the viewer does; gives its line too. */
const seedTrace = async (r: Runner, sim: Sim, config: 'base' | 'churn' | 'derive' | 'disk' | 'lapse', seed: number): Promise<{ tr: Trace, line: string, trace: SeedTrace }> => {
  const line = await r.seed(config, seed)
  const trace = r.tapes.trace as SeedTrace
  return { tr: new Trace(`${config}-${seed}`, worldSource(sim, `${config}-${seed}`, trace)), line, trace }
}

/** An event's bytes, for a body under 16 KiB. */
const event = (kind: number, body: Uint8Array): Uint8Array => Uint8Array.from([kind, ...(body.length < 128 ? [body.length] : [(body.length & 127) | 128, body.length >> 7]), ...body])
/** A frame taken in part, as its event holds it (SHAPES 10.4, kind 25): the frame's head and the messages taken, each with its place and its bytes whole; null in the pointer form. */
const partIn = (ev: ReturnType<typeof events>[number]): { of: number, head: Buffer, ms: { place: number, verb: number, bytes: Uint8Array }[] } | null => {
  const { frame, pointed, part } = frameEvent(ev.body, true)
  if (pointed || part === null) return null
  const ms = messagesOf(frame, false, part.list).map((m) => ({ place: m.place, verb: m.verb, bytes: frame.subarray(m.body.byteOffset - frame.byteOffset - MESSAGE_HEAD, m.body.byteOffset - frame.byteOffset + m.body.length) }))
  return { of: part.of, head: Buffer.from(frame.subarray(0, HEAD)), ms }
}

/** What the viewer finds by its keys (spec/SHELL.md 2.15) is what a scan of the whole trace finds. */
const scanned = (tr: Trace): void => {
  const on = (a: At, b: At): boolean => a.s === b.s && a.l === b.l && a.k === b.k
  const paths = tr.writes().map((w) => follow(tr, w))
  for (const { arrivals, seals, applies } of paths) {
    for (const c of arrivals) {
      assert.deepEqual(tr.answersTo(c), tr.answers.filter((a) => a.s === c.s && a.l === c.l && a.link === c.link && a.ask === c.ask), 'the answers to a copy')
      assert.equal(tr.shared(c), tr.answers.some((a) => a.s === c.s && a.l === c.l && a.link !== c.link && a.ask === c.ask), 'an ask number another link carried')
    }
    for (const b of seals) {
      const at = tr.appended.filter((f) => on(f, b) && f.group === b.group && f.index === b.index)
      assert.equal(tr.appendedOf(b), at.find((f) => f.n >= b.n) ?? at[0] ?? null, 'a seal\'s own entry')
    }
    for (const a of applies) assert.equal(tr.commitOf(a), tr.commits.find((f) => on(f, a) && f.group === a.group && f.index >= a.index && f.n <= a.n) ?? null, 'the commit that covered an apply')
    for (const { sub } of paths.flatMap((x) => x.second)) if (sub !== null) assert.ok(tr.subsOf(sub.resource).includes(sub), 'a SUB by its resource')
  }
}

/** Under `group` a sub is on its group's thread alone, and what a sub is sent comes from there; and a server's own writes are numbered as it made them. */
const onOneThread = (tr: Trace): void => {
  const thread = new Map<string, number>()
  for (const subs of tr.subs.values()) {
    for (const sb of subs) {
      const group = `${sb.s}/${sb.l}/${sb.resource}:${sb.slot === null ? sb.group : sb.slot < 2048 ? 0 : 1}`
      assert.equal(thread.get(group) ?? sb.k, sb.k, `a SUB of ${group} on two threads`)
      thread.set(group, sb.k)
      assert.equal(tr.subOf({ ...sb, k: sb.k + 100, n: 1e9 }, sb.link, sb.sub), undefined, 'a SUB found from another thread')
    }
  }
  for (const h of tr.heard) assert.equal(tr.subOf(h.at, h.link, h.sub)?.k, h.at.k, 'a DELTA\'s SUB is on its own thread')
  for (const own of tr.own) {
    for (const [i, a] of own.entries()) {
      const next = own[i + 1]
      assert.ok(next === undefined || a.l < next.l || (a.l === next.l && a.link === next.link && a.ask < next.ask), 'a server\'s own writes in the order it made them')
    }
  }
}

for (const threads of THREADS) test(`TEST-08: every write answered done on base seeds 1 to 3 is found once and in time order, under ${threads}`, async (t) => {
  const r = runner(t, threads)
  const sim = new Sim(module)
  const sum: Counts = { done: 0, own: 0, lease: 0, forwards: 0, shared: 0, delta: 0, lost: 0, hands: 0, parts: 0 }
  try {
    await r.load()
    for (const seed of SEEDS) {
      const done0 = r.counts.tally.done, own0 = r.counts.ownDone
      const { tr } = await seedTrace(r, sim, 'base', seed)
      const c = checkTrace(tr)
      assert.equal(c.red, null, `base seed ${seed}`)
      // Every write the runner saw told done is one the viewer found and checked (changed in the
      // build, stricter: an own write forwarded to a server read before its own was missed).
      assert.equal(c.counts.done - c.counts.own, r.counts.tally.done - done0, `base seed ${seed}: client writes done`)
      // The runner counts its apps' own writes; a life's lease writes, are own writes the viewer
      // follows too, counted apart.
      assert.equal(c.counts.own - c.counts.lease, r.counts.ownDone - own0, `base seed ${seed}: own writes done`)
      for (const k of Object.keys(sum) as (keyof Counts)[]) sum[k] += c.counts[k]
      scanned(tr)
      onOneThread(tr)
    }
  } finally {
    r.close()
  }
  // What the seeds must show, each at 1 or more.
  assert.ok(sum.done - sum.own > 0, `client writes done: ${JSON.stringify(sum)}`)
  // A world's check never passes a write by a lost tape end (spec/DEBUGGER.md 4).
  assert.equal(sum.lost, 0)
  assert.ok(sum.own - sum.lease > 0, 'own writes done')
  assert.ok(sum.lease > 0, 'a lease\'s write done')
  assert.ok(sum.forwards > 0, 'a forward')
  assert.ok(sum.shared > 0, 'an ask number another link of the same server life carried (RP10\'s ground)')
  assert.ok(sum.delta > 0, 'a write in another client\'s DELTA')
  assert.ok(sum.shared < sum.done, 'an ask number no other link of its server life carried')
  // Only a life of several threads has anything between them.
  if (threads === 'one') assert.deepEqual([sum.hands, sum.parts], [0, 0])
  else assert.ok(sum.hands > 0 && sum.parts > 0, `hand-offs and frames taken in part: ${JSON.stringify(sum)}`)
})

// No tape holds a Raft fact, so the appended, commit
// and apply hops come from the replay's sent view, and the check holds the same.
for (const threads of THREADS) test(`TEST-08 on disk: every write answered done on seeds 1 to 3 is found once and in time order, under ${threads}`, async (t) => {
  const r = runner(t, threads)
  const sim = new Sim(module)
  let done = 0, appended = 0, commits = 0
  try {
    await r.load()
    for (const seed of SEEDS) {
      const done0 = r.counts.tally.done
      const { tr } = await seedTrace(r, sim, 'disk', seed)
      assert.deepEqual(tr.gaps, [], `disk seed ${seed}: every life replays`)
      const c = checkTrace(tr)
      assert.equal(c.red, null, `disk seed ${seed}`)
      assert.equal(c.counts.done - c.counts.own, r.counts.tally.done - done0, `disk seed ${seed}: client writes done`)
      done += c.counts.done
      appended += tr.appended.length
      commits += tr.commits.length
    }
  } finally {
    r.close()
  }
  assert.ok(done > 0 && appended > 0 && commits > 0, `done ${done}, appended ${appended}, commits ${commits}`)
})

test('TEST-08 where rows are removed: churn seeds whose picture came after a write\'s row was gone', async (t) => {
  // Red before a picture held a write by its place (spec/RECORDER.md 2.10): the seeds are the first that were.
  for (const [threads, seeds] of [['group', [30, 52]], ['shared3', [33, 34]]] as const) {
    const r = runner(t, threads)
    const sim = new Sim(module)
    try {
      await r.load()
      for (const seed of seeds) {
        const c = checkTrace((await seedTrace(r, sim, 'churn', seed)).tr)
        assert.equal(c.red, null, `churn seed ${seed} under ${threads}`)
        assert.ok(c.counts.done > 0, 'a write done')
      }
    } finally {
      r.close()
    }
  }
})

for (const threads of THREADS) test(`the check's rows: each fault planted in what the viewer found is red by its name, under ${threads}`, async (t) => {
  const r = runner(t, threads)
  const sim = new Sim(module)
  let tr: Trace
  try {
    await r.load()
    tr = (await seedTrace(r, sim, 'base', 1)).tr
  } finally {
    r.close()
  }
  // A client write answered done whose latest copy's ask number another link of its life carried.
  const paths = tr.writes().map((w) => follow(tr, w)).filter((p) => isDone(tr, p))
  const p = paths.find((x) => x.w.process !== null && x.latest !== null && tr.answers.filter((a) => a.s === x.latest?.s && a.ask === x.latest.ask).length > 1) as Path
  assert.ok(p !== undefined, 'such a write')
  assert.equal(check(tr, p), null)
  const latest = p.latest as NonNullable<Path['latest']>
  const answer = p.answers[0] as Path['answers'][number]
  const placed = p.placed[0] as Path['placed'][number]
  const seal = p.seals.find((b) => b.key === placed.key) as Path['seals'][number]
  // The seal after the answer, with what follows the seal moved too, so no earlier check fires.
  const shifted = (x: Path, sl: Path['seals'][number], an: Path['answers'][number]): Path => {
    const d = an.t - sl.t + 1
    return { ...x, seals: x.seals.map((b) => (b.key === sl.key ? { ...b, t: b.t + d } : b)), appended: x.appended === null ? null : { ...x.appended, t: x.appended.t + d }, applies: x.applies.map((b) => ({ ...b, t: b.t + d })) }
  }
  // A write another client's DELTA held and its callback followed.
  const other = paths.find((x) => x.second.some((y) => y.hit !== null && !y.picture && y.callback !== null)) as Path
  assert.ok(other !== undefined, 'a write with a DELTA and a callback')
  assert.equal(check(tr, other), null)
  const calledBack: Path = { ...other, second: other.second.map((y) => (y.hit === null || y.callback === null ? y : { ...y, callback: { ...y.callback, at: y.hit.t - 1 } })) }
  // The write with records at `seqs`, of an ask that makes `makes`, and answered with the version before its own.
  const made = (seqs: readonly number[], makes: number | null, nothing = false): Path => ({ ...p, latest: { ...latest, makes }, placed: [{ ...placed, seqs, nothing }] })
  const stood = { ...answer, version: { epoch: 0, seq: placed.seq - 1 } }
  const rows: [string, Path, RegExp][] = [
    // RP10's row: the answer joined by the ask number alone, on the copy's server.
    ['RP10', { ...p, answers: tr.answers.filter((a) => a.s === latest.s && a.ask === latest.ask) }, /: its answer: \d+ found to ask \d+ on link \d+ of server \d life \d+(?: thread \d+)?$/],
    ['no answer', { ...p, answers: [] }, /: its answer: 0 found/],
    ['an answer on another thread than its ask', { ...p, answers: [{ ...answer, k: answer.k + 1 }] }, /: its answer: on server \d life \d+ thread \d+, but its latest copy came to server \d life \d+/],
    ['another version', { ...p, answers: [{ ...answer, version: { epoch: 0, seq: placed.seq + 1 } }] }, /: its answer: version 0\.\d+, not its record's 0\.\d+ \(\d+:\d+\)$/],
    ['not done', { ...p, answers: [{ ...answer, code: 50 }] }, /: its answer: code 50, not done$/],
    ['its input twice', { ...p, arrivals: [...p.arrivals, { ...latest }] }, /: its input: its latest copy, \d+, arrived 2 times$/],
    ['no seal', { ...p, seals: [] }, /: its ask: no batch proposed holds it$/],
    ['two committed seals', { ...p, seals: [...p.seals, { ...seal }] }, /: its ask: 2 of its sealed batches are the one committed$/],
    ['two records', { ...p, placed: [...p.placed, { ...placed, index: placed.index + 1 }] }, /: its record: 2 committed, at /],
    ['other bytes on a copy', { ...p, applies: [...p.applies, { ...(p.applies[0] as Path['applies'][number]), key: 'other' }] }, /: its record: index \d+ of group \S+ holds other bytes on another copy$/],
    ['a DELTA at another place', { ...p, carried: [{ ...latest, link: 9, sub: 0, slot: placed.slot, epoch: placed.epoch, seq: placed.seq + 1, resource: placed.resource }] }, /: its record: a DELTA on server \d life \d+(?: thread \d+)? link 9 carries it at \d+:\d+ epoch 0, not \d+:\d+ epoch 0$/],
    ['the history line before its answer', { ...p, w: { ...p.w, told: { ...(p.w.told as NonNullable<Path['w']['told']>), at: answer.t - 1 } } }, /: out of time order: its answer before its history line \(\d+ ms after \d+ ms\)$/],
    ['the history line at another version', { ...p, w: { ...p.w, told: { ...(p.w.told as NonNullable<Path['w']['told']>), version: versionText(0, placed.seq + 1) } } }, /: its history line: version 0\.\d+, not its record's 0\.\d+ \(\d+:\d+\)$/],
    ['a seal after its leader\'s appended', { ...p, seals: p.seals.map((b) => (b.key === placed.key ? { ...b, t: b.t + 1000 } : b)) }, /: out of time order: its seal before the leader's appended \(\d+ ms after \d+ ms\)$/],
    // Whole positions: only an epoch changes, the sequence is the record's.
    ['another epoch in the answer', { ...p, answers: [{ ...answer, version: { epoch: 1, seq: placed.seq } }] }, /: its answer: version 1\.\d+, not its record's 0\.\d+ \(\d+:\d+\)$/],
    ['another epoch in the history line', { ...p, w: { ...p.w, told: { ...(p.w.told as NonNullable<Path['w']['told']>), version: versionText(1, placed.seq) } } }, /: its history line: version 1\.\d+, not its record's 0\.\d+ \(\d+:\d+\)$/],
    ['another epoch in a DELTA', { ...p, carried: [{ ...latest, link: 9, sub: 0, slot: placed.slot, epoch: placed.epoch + 1, seq: placed.seq, resource: placed.resource }] }, /: its record: a DELTA on server \d life \d+(?: thread \d+)? link 9 carries it at \d+:\d+ epoch 1, not \d+:\d+ epoch 0$/],
    // Each time-order check, planted wrong on a path the viewer found.
    ['the call after its first arrival', { ...p, w: { ...p.w, invoked: (p.arrivals[0] as Path['arrivals'][number]).t + 1 } }, /: out of time order: the call before its first arrival \(\d+ ms after \d+ ms\)$/],
    ['no copy before the seal', { ...p, arrivals: p.arrivals.map((a) => (a.s === seal.s && a.l === seal.l ? { ...a, n: seal.n + 1 } : a)) }, /: out of time order: no copy arrived on server \d life \d+(?: thread \d+)? before its seal$/],
    ['no copy on the seal\'s own thread', { ...p, arrivals: p.arrivals.map((a) => (a.s === seal.s && a.l === seal.l ? { ...a, k: a.k + 1 } : a)) }, /: out of time order: no copy arrived on server \d life \d+(?: thread \d+)? before its seal$/],
    ['the seal after a copy\'s apply', { ...p, applies: p.applies.map((x) => ({ ...x, t: seal.t - 1 })) }, /: out of time order: its seal before server \d's apply \(\d+ ms after -?\d+ ms\)$/],
    ['the latest copy after its answer', { ...p, latest: { ...latest, t: answer.t + 1 } }, /: out of time order: its latest copy before its answer \(\d+ ms after \d+ ms\)$/],
    ['the seal after its answer', shifted(p, seal, answer), /: out of time order: its seal before its answer \(\d+ ms after \d+ ms\)$/],
    ['a DELTA before its server\'s apply', { ...p, carried: [{ ...latest, s: (p.applies[0] as Path['applies'][number]).s, l: (p.applies[0] as Path['applies'][number]).l, n: 0, link: 9, sub: 0, slot: placed.slot, epoch: placed.epoch, seq: placed.seq, resource: placed.resource }] }, /: out of time order: a DELTA on server \d life \d+(?: thread \d+)? before that (?:life|thread) applied it$/],
    ['a DELTA on another thread than its apply', { ...p, carried: p.applies.slice(0, 1).map((x) => ({ ...x, k: x.k + 1, n: 1e9, link: 9, sub: 0, slot: placed.slot, epoch: placed.epoch, seq: placed.seq, resource: placed.resource })) }, /: out of time order: a DELTA on server \d life \d+ thread \d+ before that (?:life|thread) applied it$/],
    ['a callback before its DELTA', calledBack, /: out of time order: client \d's DELTA before its callback \(\d+ ms after -?\d+ ms\)$/],
    ['no appended fact', { ...p, appended: null }, /: on the leader's disk: no appended fact for its index on the sealing server$/],
    // An ask makes as many records as it has writes, one after another in one batch.
    ['a record more than its ask makes', made([placed.seq - 1, placed.seq], 1), /: its record: 2 in one batch, the last at \d+:\d+, and its ask makes 1$/],
    ['a record fewer', made([placed.seq], 2), /: its record: 1 in one batch, the last at \d+:\d+, and its ask makes 2$/],
    ['a record of another between them', made([placed.seq - 2, placed.seq], 2), /: its records: at \d+:-?\d+, \d+:\d+, not one after another$/],
    ['a remove of nothing told its record\'s own version', made([placed.seq], 1, true), /: its answer: version 0\.\d+, not its record's 0\.\d+ \(\d+:\d+\)$/],
    ['its history line told that too', { ...made([placed.seq], 1, true), answers: [stood] }, /: its history line: version 0\.\d+, not its record's 0\.\d+ \(\d+:\d+\)$/],
    ['a room write that changed nothing told an older version', { ...made([placed.seq], null, true), answers: [stood] }, /: its answer: version 0\.\d+, not its record's 0\.\d+ \(\d+:\d+\)$/],
  ]
  for (const [name, planted, want] of rows) assert.match(check(tr, planted) ?? 'green', want, name)
  const right: [string, Path][] = [
    ['a batch of two writes', made([placed.seq - 1, placed.seq], 2)],
    ['a merge or a room write of two records', made([placed.seq - 1, placed.seq], null)],
    ['a DELTA of a batch\'s first write', { ...made([placed.seq - 1, placed.seq], 2), carried: p.applies.slice(0, 1).map((x) => ({ ...x, n: 1e9, t: x.t + 1000, link: 9, sub: 0, slot: placed.slot, epoch: placed.epoch, seq: placed.seq - 1, resource: placed.resource })) }],
    ['a room write that changed nothing', made([placed.seq], null, true)],
    ['a remove of nothing told the version the row stood at', { ...made([placed.seq], 1, true), answers: [stood], w: { ...p.w, told: { ...(p.w.told as NonNullable<Path['w']['told']>), version: versionText(0, placed.seq - 1) } } }],
  ]
  for (const [name, x] of right) assert.equal(check(tr, x), null, name)
  // A server's own write's answer is in the main thread's take, thread 0's, and on no other.
  const ours = paths.find((x) => x.w.process === null) as Path
  assert.ok(ours !== undefined, 'a server\'s own write done')
  assert.equal(check(tr, ours), null)
  assert.match(check(tr, { ...ours, answers: ours.answers.map((a) => ({ ...a, k: a.k + 1 })) }) ?? 'green', /: its answer: on server \d life \d+ thread 1, but its latest copy came to server \d life \d+(?: thread \d+)?$/, 'an own write answered on another thread')
  // A sub number a link used again is its last SUB's before the DELTA, not its first.
  const [key, sbs] = [...tr.subs][0] as [string, NonNullable<ReturnType<Trace['subs']['get']>>]
  const sb = sbs.at(-1) as (typeof sbs)[number]
  const again = { ...sb, n: sb.n + 5 }
  tr.subs.set(key, [...sbs, again])
  assert.equal(tr.subOf({ ...sb, n: again.n - 1 }, sb.link, sb.sub), sb, 'a SUB before its number was used again')
  assert.equal(tr.subOf({ ...sb, n: again.n + 1 }, sb.link, sb.sub), again, 'a sub number used again')
  tr.subs.set(key, sbs)
  // No quiet skip: a viewer that finds no SUB for a DELTA is red, whatever the writes say.
  assert.equal(checkTrace(tr).red, null)
  assert.ok(tr.heard.length > 0, 'DELTAs were sent')
  const subs = [...tr.subs]
  tr.subs.clear()
  assert.match(checkTrace(tr).red ?? 'green', /^view base-1: its DELTA's SUB: a (DELTA|SNAP) on server \d life \d+(?: thread \d+)? link \d+ to sub \d+ has no SUB before it on that link$/, 'no SUB found')
  for (const [k, xs] of subs) tr.subs.set(k, xs)
  // The trace's own count: a client write its history shows done that the viewer does not follow is red.
  assert.equal(checkTrace(tr).red, null)
  const lines = tr.lines as NonNullable<Trace['lines']>
  const gone = lines.findIndex((x) => x.type === 'invoke' && x.process === p.w.process && x.number === p.w.number && x.slot === p.w.slot)
  assert.ok(gone >= 0, 'the write\'s invoke line')
  const [dropped] = lines.splice(gone, 1)
  assert.match(checkTrace(tr).red ?? 'green', /^view base-1: its history count: \d+ client writes answered done in the history, \d+ followed$/, 'a done write not followed')
  lines.splice(gone, 0, dropped as NonNullable<typeof dropped>)
  assert.equal(checkTrace(tr).red, null)
})

/** The sent view's records: each its kind and its bytes (spec/SHELL.md 2.15). */
const records = (v: Uint8Array): { kind: number, bytes: Uint8Array }[] => {
  const dv = new DataView(v.buffer, v.byteOffset, v.byteLength)
  // Where each record's length is, after its kind and input; none: 31 bytes.
  const at: Record<number, number> = { 1: 9, 2: 23, 5: 31, 6: 16 }
  const out: { kind: number, bytes: Uint8Array }[] = []
  for (let i = 0; i < v.length;) {
    const kind = v[i] as number, len = at[kind]
    const end = len === undefined ? i + 31 : i + len + 4 + dv.getUint32(i + len, true)
    out.push({ kind, bytes: v.subarray(i, end) })
    i = end
  }
  return out
}

// Under `group`, and where groups of several resources share a thread. Four threads: on fewer the two
// threads this looks between have too few hand-offs of one form.
for (const threads of ['group', 'shared4'] as const) test(`what a life's threads had between them: an ask on no list or on two, a hand-off no thread sent and one passed over are each red by name, under ${threads}`, async (t) => {
  const r = runner(t, threads)
  const sim = new Sim(module)
  let trace: SeedTrace
  try {
    await r.load()
    ;({ trace } = await seedTrace(r, sim, 'base', 1))
  } finally {
    r.close()
  }
  const src = worldSource(sim, 'base-1', trace)
  // Each life's views, made once.
  const whole: Source = { ...src, servers: src.servers.map((lives) => lives.map((x) => {
    const v = x.views()
    return { ...x, views: () => v }
  })) }
  const read = new Trace('base-1', whole)
  assert.equal(checkTrace(read).red, null)
  /** The trace with one thread's tape and sent view as `change` leaves them. */
  const with1 = (s: number, l: number, k: number, change: { tape?: (evs: ReturnType<typeof events>) => Uint8Array[], sent?: (rs: ReturnType<typeof records>) => Uint8Array[] }): Trace => new Trace('base-1', {
    ...whole,
    servers: whole.servers.map((lives, i) => (i !== s ? lives : lives.map((x) => (x.l !== l ? x : {
      ...x,
      threads: x.threads.map((th) => {
        if (th.k !== k || change.tape === undefined) return th
        const evs = events(th.tape)
        const head = th.tape.subarray(0, (evs[0] as (typeof evs)[number]).bytes.byteOffset - th.tape.byteOffset)
        return { ...th, tape: new Uint8Array(Buffer.concat([head, ...change.tape(evs)])) }
      }),
      views: () => {
        const v = x.views()
        return { ...v, sent: v.sent.map((view, at) => (at !== k || change.sent === undefined ? view : new Uint8Array(Buffer.concat(change.sent(records(view as Uint8Array)))))) }
      },
    })))),
  })
  const red = (tr: Trace, want: RegExp, name: string): void => assert.match(checkTrace(tr).red ?? 'green', want, name)
  const { part: PART, hand: HAND } = TAPE
  // A frame with asks that two threads took in part, and one thread's part of it: the event there,
  // and that event as it would be had the thread taken the other's messages too.
  let part: { s: number, l: number, k: number, e: number, both: Uint8Array } | null = null
  for (const [s, st] of trace.entries()) for (const [i, tapes] of st.tapes.entries()) for (const [k, tape] of tapes.entries()) {
    for (const [e, ev] of events(tape).entries()) {
      if (part !== null || ev.kind !== PART) continue
      const mine = partIn(ev)
      if (mine === null || !mine.ms.some((m) => m.verb === ASK)) continue
      for (const other of tapes.toSpliced(k, 1).flatMap(events)) {
        const its = other.kind === PART ? partIn(other) : null
        if (its === null || !its.head.equals(mine.head) || !its.ms.some((m) => m.verb === ASK)) continue
        const all = [...mine.ms, ...its.ms.filter((m) => !mine.ms.some((x) => x.place === m.place))].sort((x, y) => x.place - y.place)
        const body = Buffer.concat([ev.body.subarray(0, 4), Uint8Array.from([all.length, ...all.map((m) => m.place), mine.of]), mine.head, ...all.map((m) => m.bytes)])
        part = { s, l: i + 1, k, e, both: event(PART, body) }
        break
      }
    }
  }
  assert.ok(part !== null, 'a frame with asks taken in part')
  const { s, l, k, e, both } = part
  const bytes = (evs: ReturnType<typeof events>): Uint8Array[] => evs.map((ev) => ev.bytes)
  // Taken away from its thread's tape, the messages it listed are on no thread's list.
  red(with1(s, l, k, { tape: (evs) => bytes(evs.filter((_, i) => i !== e)) }), new RegExp(`^view base-1: a frame taken in part: the message at place \\d+ on link \\d+ of server ${s} life ${l} is on no thread's list$`), 'an ask on no list')
  // With the other's messages there too, its asks are on two threads' lists.
  red(with1(s, l, k, { tape: (evs) => evs.map((ev, i) => (i === e ? both : ev.bytes)) }), new RegExp(`^view base-1: a frame taken in part: ask \\d+ on link \\d+ of server ${s} life ${l} is on the lists of threads \\d+ and \\d+$`), 'an ask on two lists')
  // The same frame again at one thread's tape's end: the second is a frame of its own, and its other asks are on no list.
  red(with1(s, l, k, { tape: (evs) => [...bytes(evs), (evs[e] as (typeof evs)[number]).bytes] }), new RegExp(`^view base-1: a frame taken in part: the message at place \\d+ on link \\d+ of server ${s} life ${l} is on no thread's list$`), 'an equal frame\'s ask on no list')
  // Thread 1's first leader known (form 1) that its resource's other thread took: not on its sender's
  // view, no thread sent it; not on its receiver's tape, it was passed over.
  const sent = records(whole.servers[0]?.[0]?.views().sent[1] as Uint8Array).findIndex((x) => x.kind === 6 && x.bytes[20] === 1)
  assert.ok(sent >= 0, 'a form 1 thread 1 sent')
  red(with1(0, 1, 1, { sent: (rs) => rs.filter((_, i) => i !== sent).map((x) => x.bytes) }), /^view base-1: a hand-off of form 1: server 0 life 1 thread 2 took it at input \d+, and no thread sent it$/, 'a hand-off no thread sent')
  const body = Buffer.from(records(whole.servers[0]?.[0]?.views().sent[1] as Uint8Array)[sent]?.bytes.subarray(20) as Uint8Array)
  const took = (evs: ReturnType<typeof events>): Uint8Array[] => {
    const at = evs.findIndex((ev) => ev.kind === HAND && body.equals(ev.body))
    assert.ok(at >= 0, 'its arrival')
    return bytes(evs.filter((_, i) => i !== at))
  }
  red(with1(0, 1, 2, { tape: took }), /^view base-1: a hand-off of form 1: server 0 life 1 thread 1 sent it to thread 2 at input \d+, which never took it and took a later one$/, 'a hand-off passed over')
  // One passed over after others were taken is red too, not the first alone.
  const known = records(whole.servers[0]?.[0]?.views().sent[1] as Uint8Array).filter((x) => x.kind === 6 && x.bytes[20] === 1).map((x) => Buffer.from(x.bytes.subarray(20)))
  const second = known.slice(1, -1).find((x) => known.filter((y) => y.equals(x)).length === 1)
  assert.ok(second !== undefined, 'a hand-off with bytes of its own, not the first and not the last')
  red(with1(0, 1, 2, { tape: (evs) => bytes(evs.filter((ev) => ev.kind !== HAND || !second.equals(ev.body))) }), /^view base-1: a hand-off of form 1: server 0 life 1 thread 1 sent it to thread 2 at input \d+, which never took it and took a later one$/, 'a later hand-off passed over')
  // Each form a thread alone sends (spec/SHELL.md 2.15) needs its sender.
  for (const form of [1, 2, 5, 6, 8]) red(with1(0, 1, 1, { tape: (evs) => [...bytes(evs), Uint8Array.from([HAND, 22, form, 1, ...new Array<number>(20).fill(0)])] }), new RegExp(`^view base-1: a hand-off of form ${form}: server 0 life 1 thread 1 took it at input \\d+, and no thread sent it$`), `form ${form} that no thread sent`)
  // A lapse applied (form 7, its last byte 1) comes from a thread; one never applied (0) is `io`'s, and needs no sender.
  const lapse = (applied: number) => (evs: ReturnType<typeof events>): Uint8Array[] => [...bytes(evs), Uint8Array.from([HAND, 3, 7, 1, applied])]
  assert.equal(with1(0, 1, 1, { tape: lapse(0) }).threads().red, null, 'a lapse never applied')
  red(with1(0, 1, 1, { tape: lapse(1) }), /^view base-1: a hand-off of form 7: server 0 life 1 thread 1 took it at input \d+, and no thread sent it$/, 'a lapse applied that no thread sent')
})

test('a lapse\'s hand-offs go to every thread but the sender where groups of several resources share the threads, and to neither of `#sessions`\' two under group', async (t) => {
  const HAND = TAPE.hand
  for (const threads of ['shared2', 'group'] as const) {
    const r = runner(t, threads)
    const sim = new Sim(module)
    let trace: SeedTrace, tr: Trace
    try {
      await r.load()
      ;({ tr, trace } = await seedTrace(r, sim, 'lapse', 1))
    } finally {
      r.close()
    }
    assert.equal(checkTrace(tr).red, null, threads)
    const src = worldSource(sim, 'lapse-1', trace)
    assert.ok(src.servers.every((lives) => lives.every((x) => x.shared === (threads === 'shared2'))), 'the run says how its groups sat')
    const whole = src.servers.map((lives) => lives.map((x) => {
      const v = x.views()
      return { ...x, views: () => v }
    }))
    const as = (shared: boolean, plant?: { s: number, l: number, k: number, body: Uint8Array }): Trace => new Trace('lapse-1', {
      ...src,
      servers: whole.map((lives, s) => lives.map((x) => ({
        ...x,
        shared,
        threads: x.threads.map((th) => (plant === undefined || plant.s !== s || plant.l !== x.l || plant.k !== th.k ? th : { ...th, tape: new Uint8Array(Buffer.concat([th.tape, Uint8Array.from([HAND, plant.body.length, ...plant.body])])) })),
      }))),
    })
    const red = /^a hand-off of form [27]: server \d+ life \d+ thread \d+ took it at input \d+, and no thread sent it$/
    /** The trace with every hand-off of `form` off every tape: no thread took one. */
    const cut = (form: number): Trace => new Trace('lapse-1', {
      ...src,
      servers: whole.map((lives) => lives.map((x) => ({
        ...x,
        threads: x.threads.map((th) => {
          const evs = events(th.tape)
          const head = th.tape.subarray(0, (evs[0] as (typeof evs)[number]).bytes.byteOffset - th.tape.byteOffset)
          return { ...th, tape: new Uint8Array(Buffer.concat([head, ...evs.filter((ev) => ev.kind !== HAND || ev.body[0] !== form).map((ev) => ev.bytes)])) }
        }),
      }))),
    })
    for (const form of [2, 7]) assert.match(checkTrace(cut(form)).red ?? 'green', new RegExp(`^view lapse-1: a hand-off of form ${form}: server \\d+ life \\d+ thread \\d+ sent it to thread \\d+ at input \\d+, which never took it and `), `no thread took a form ${form}, under ${threads}`)
    if (threads === 'shared2') {
      // Read as a thread a group, the one the other `#sessions` thread took has no sender.
      assert.match(as(false).threads().red ?? 'green', red, 'shared threads read as a thread a group')
      continue
    }
    // Under group, a lapse fed (form 2) that `#sessions`' other thread took is one no thread sent it.
    let fed: { s: number, l: number, k: number, body: Uint8Array } | null = null
    for (const [s, lives] of whole.entries()) for (const x of lives) for (const [k, view] of x.views().sent.entries()) {
      const one = records(view as Uint8Array).find((y) => y.kind === 6 && y.bytes[20] === 2)
      if (one === undefined || fed !== null) continue
      // Under group each resource's two threads are made together: 1 and 2, 3 and 4.
      fed = { s, l: x.l, k: k % 2 === 1 ? k + 1 : k - 1, body: one.bytes.subarray(20) }
    }
    assert.ok(fed !== null && fed.body.length < 128, 'a lapse fed')
    assert.match(as(false, fed).threads().red ?? 'green', red, 'a lapse at the other thread of the system resource')
    // Read as shared threads, each lapse that thread did not take was owed to it.
    assert.match(as(true).threads().red ?? 'green', /^a hand-off of form [27]: server \d+ life \d+ thread \d+ sent it to thread \d+ at input \d+, which never took it and /, 'a thread a group read as shared threads')
  }
})

test('a real run\'s folder says how its groups sat on their threads, or is refused', (t) => {
  const folder = scratch(t)
  mkdirSync(path.join(folder, 's0'))
  writeFileSync(path.join(folder, 's0', '1-0.tape'), new Uint8Array(0))
  assert.throws(() => readReal(folder), /1\.threads: it is not there; make the folder again with io's example trace$/)
  writeFileSync(path.join(folder, 's0', '1.threads'), 'shared')
  assert.throws(() => readReal(folder), /1\.threads: it says "shared"; make the folder again/)
  // What it says is what the check goes by: thread 2 took a lapse its resource's other thread sent.
  const u64 = (n: number): number[] => [...new Uint8Array(BigUint64Array.of(BigInt(n)).buffer)]
  const ev = (kind: number, body: number[]): number[] => [kind, body.length, ...body]
  const tick = (ms: number): number[] => ev(3, [...u64(ms * 1e6), ...u64(1e6 + ms)])
  const open = (group: number): number[] => ev(23, [10, 1, 1, group, 0, ...new Array<number>(16).fill(7), 1, 111])
  const lapse = [2, 1, 1, ...u64(9)], end = ev(17, [...u64(63), ...u64(0)]), head = new Array<number>(HEADER).fill(0)
  const files: Record<string, number[]> = {
    '1-0.tape': [...head, ...tick(0), ...end],
    '1-1.tape': [...head, ...tick(0), ...open(0), ...tick(10), ...end],
    '1-2.tape': [...head, ...tick(0), ...open(1), ...tick(10), ...ev(23, lapse), ...end],
    '1-0.sent': [], '1-2.sent': [], '1.lines': [],
    '1-1.sent': [6, 3, 0, 0, 0, 2, ...u64(1), 0, 0, lapse.length, 0, 0, 0, ...lapse],
  }
  for (const [name, bytes] of Object.entries(files)) writeFileSync(path.join(folder, 's0', name), Uint8Array.from(bytes))
  for (const [says, want] of [['shared 2', null], ['group', 'a hand-off of form 2: server 0 life 1 thread 2 took it at input 4, and no thread sent it']] as const) {
    writeFileSync(path.join(folder, 's0', '1.threads'), says)
    assert.equal(readReal(folder).threads().red, want, says)
  }
})

// What a hard kill's lost tape ends excuse on a real run (spec/SHELL.md 2.15; spec/DEBUGGER.md 4,
// rule 1): what the ends of the tapes that lost them can hold, and no more. The runs are a seed's,
// read as a real run's, each tape ended as a clean stop ends it or cut: a seed
// for each setting, whose run holds every case, the first from 1.
for (const threads of ['group', 'shared4'] as const) test(`a real run's lost tape ends excuse what they can hold alone: an ask, a hand-off and a seal, under ${threads}`, async (t) => {
  const seed = threads === 'shared4' ? 36 : 20
  const r = runner(t, threads)
  const sim = new Sim(module)
  let trace: SeedTrace
  try {
    await r.load()
    ;({ trace } = await seedTrace(r, sim, 'base', seed))
  } finally {
    r.close()
  }
  const src = worldSource(sim, `base-${seed}`, trace)
  const { frame: FRAME, part: PART, hand: HAND, digest: DIGEST } = TAPE
  /** A link's down (SHAPES 11.10), its own number here: the viewer reads it by `TAPE`'s. */
  const LINK_DOWN = 10
  type Events = ReturnType<typeof events>
  const lives = src.servers.map((ls) => ls.map((x) => ({ x, views: x.views(), evs: x.threads.map((th) => events(th.tape)) })))
  const headOf = (tape: Uint8Array, evs: Events): Uint8Array => tape.subarray(0, (evs[0] as Events[number]).bytes.byteOffset - tape.byteOffset)
  /** A digest of so many inputs. A world's tape has one after each input, a real one at a spacing (64 here) and at a clean stop. */
  const digest = (inputs: bigint): Uint8Array => {
    const out = new Uint8Array(18)
    out.set([DIGEST, 16])
    new DataView(out.buffer).setBigUint64(2, inputs, true)
    return out
  }
  /** A frame taken in part, with no place on its list and no message. */
  const bare = (ev: Events[number]): Uint8Array => {
    const { of, head } = partIn(ev) as NonNullable<ReturnType<typeof partIn>>
    return event(PART, Uint8Array.from([...ev.body.subarray(0, 4), 0, of, ...head]))
  }
  /**
   * The seed read as a real run. `change`, for one life's thread: the events kept, whether its tape
   * lost its end (each link's down went with it), one whose list of asks names none, a link whose
   * down comes last, whether its one digest is the clean stop's own, and its sent view.
   */
  interface Change { readonly keep?: (e: number) => boolean, readonly bare?: number, readonly lost?: boolean, readonly down?: number, readonly short?: boolean, readonly sent?: (x: ReturnType<typeof records>[number], i: number) => boolean }
  const real = (s: number, l: number, change: Record<number, Change>): Trace => new Trace(`base-${seed}`, {
    run: null,
    history: undefined,
    servers: lives.map((ls, i) => ls.map(({ x, views, evs }) => {
      const of = (k: number): Change => (i === s && x.l === l ? change[k] ?? {} : {})
      return {
        ...x,
        threads: x.threads.map((th, at) => {
          const c = of(th.k), own = evs[at] as Events
          const kept = own.filter((ev, e) => ev.kind !== DIGEST && !(c.lost === true && ev.kind === LINK_DOWN) && (c.keep?.(e) ?? true)).map((ev) => (ev === own[c.bare ?? -1] ? bare(ev) : ev.bytes))
          if (c.down !== undefined) kept.push(Uint8Array.from([LINK_DOWN, 4, ...new Uint8Array(Uint32Array.of(c.down).buffer)]))
          const first = c.short === true ? [] : [digest(64n)]
          return { ...th, tape: new Uint8Array(Buffer.concat([headOf(th.tape, own), ...first, ...kept, c.lost === true ? Uint8Array.from([HAND, 1, 10]) : digest(c.short === true ? 63n : 64_001n)])) }
        }),
        views: () => ({ ...views, sent: views.sent.map((v, k) => (of(k).sent === undefined ? v : new Uint8Array(Buffer.concat(records(v as Uint8Array).filter((y, n) => of(k).sent?.(y, n) ?? true).map((y) => y.bytes))))) }),
      }
    })),
  })
  const none = real(0, 1, {})
  assert.equal(checkTrace(none).red, null)
  assert.equal(checkTrace(none).counts.lost, 0)

  // An ask of a frame taken in part, whose thread took a later ask of the same link: the tape cut
  // before that frame, and the frame taken away from the middle.
  const asksOf = (evs: Events): { e: number, link: number, part: boolean, highest: number, others: boolean }[] => evs.flatMap((ev, e) => {
    // Not in the pointer form, which a client's frame never has.
    if ((ev.kind !== FRAME && ev.kind !== PART) || (ev.body[3] as number) >= 128) return []
    try {
      const { link, frame, part } = frameEvent(ev.body, ev.kind === PART)
      const ms = messagesOf(frame, false, part?.list)
      const mine = ms.filter((m) => m.verb === ASK).map((m) => readAsk(m.flags, m.body).ask)
      if (mine.length === 0) return []
      return [{ e, link, part: part !== null, highest: Math.max(...mine), others: part !== null && part.of > ms.length }]
    } catch {
      // A scripted bad frame, or one with a bad ask, is passed over, as the viewer passes it over.
      return []
    }
  })
  // A client's link: a member's holds asks of several threads, each numbered on its own.
  type Found = { s: number, l: number, k: number, e: number, link: number, none: number }
  const inPart = (earlier: boolean): Found => {
    for (const [s, ls] of lives.entries()) for (const { x, evs } of ls) for (const [at, th] of x.threads.entries()) {
      const asks = asksOf(evs[at] as Events).filter((q) => q.highest < 2 ** 40)
      const one = asks.find((p) => p.part && p.others && asks.some((q) => q.link === p.link && q.e > p.e && q.highest > p.highest) && asks.some((q) => q.link === p.link && q.e < p.e) === earlier)
      // A thread but the front with no ask of that link at all.
      const none = x.threads.find((o, i) => o.k > 0 && o.k !== th.k && !asksOf(evs[i] as Events).some((q) => q.link === one?.link))
      if (th.k > 0 && one !== undefined && none !== undefined) return { s, l: x.l, k: th.k, e: one.e, link: one.link, none: none.k }
    }
    throw new Error(`no frame taken in part with a later ask of its link, and ${earlier ? 'an' : 'no'} earlier one`)
  }
  const { s, l, k, e: at, link: on, none: other } = inPart(true)
  // What it was is on no tape, so the words may name another thread whose tape holds nothing of the link after it, and never its own.
  const onNone = new RegExp(`^a frame taken in part: the message at place \\d+ on link \\d+ of server ${s} life ${l} is on no thread's list(; server ${s} life ${l}(?! thread ${k}')( thread \\d+)?'s tape holds nothing of the link after it: .*)?$`)
  // Its thread's tape holds nothing of the link after it, as a clean stop whose wait ran out can leave it: red all the same, and said.
  const unread = (k: number): RegExp => new RegExp(`^a frame taken in part: the message at place \\d+ on link \\d+ of server ${s} life ${l} is on no thread's list; server ${s} life ${l} thread ${k}'s tape holds nothing of the link after it: a clean stop whose wait ran out can leave the thread's part unread$`)
  const early1 = inPart(false)
  const reds: [string, Trace, RegExp | null][] = [
    ['the tape cut before the frame', real(s, l, { [k]: { keep: (e) => e < at, lost: true } }), null],
    ['the same tape, the link\'s end on it', real(s, l, { [k]: { keep: (e) => e < at, down: on, lost: true } }), onNone],
    ['the same tape, but ended as a clean stop ends it', real(s, l, { [k]: { keep: (e) => e < at } }), unread(k)],
    ['another thread\'s tape cut, not the one it was on', real(s, l, { [k]: { keep: (e) => e < at }, [other]: { lost: true } }), unread(k)],
    ['taken from the middle of a tape that lost its end', real(s, l, { [k]: { keep: (e) => e !== at, lost: true } }), onNone],
    ['left off the list of its own thread, whose tape lost its end after', real(s, l, { [k]: { keep: (e) => e <= at, bare: at, lost: true } }), onNone],
    // The front takes an ask for a resource not open: not once the group's thread has taken one of the link.
    ['the front\'s tape cut, the resource known open', real(s, l, { [k]: { keep: (e) => e < at }, 0: { lost: true } }), unread(k)],
    ['the front\'s tape cut, the resource not known open', real(early1.s, early1.l, { [early1.k]: { keep: (e) => e < early1.e }, 0: { lost: true } }), null],
  ]

  // A hand-off of form 1 thread 1 sent and thread 2 took, the last and one before it.
  const sent = records(lives[0]?.[0]?.views.sent[1] as Uint8Array).flatMap((x, i) => (x.kind === 6 && x.bytes[20] === 1 ? [i] : []))
  const [early, late] = [sent[0] as number, sent.at(-1) as number]
  assert.ok(sent.length >= 2, 'two hand-offs of form 1 from thread 1')
  const unsent = /^a hand-off of form 1: server 0 life 1 thread 2 took it at input \d+, and no thread sent it$/
  reds.push(
    ['a hand-off its sender\'s lost end held', real(0, 1, { 1: { sent: (_, i) => i < late, lost: true } }), null],
    ['a hand-off with no sender, its sender\'s tape whole', real(0, 1, { 1: { sent: (_, i) => i !== late } }), unsent],
    ['a hand-off with no sender, another thread\'s end lost', real(0, 1, { 1: { sent: (_, i) => i !== late }, 3: { lost: true } }), unsent],
    ['a hand-off with no sender, its sender\'s tape short and ended by a clean stop, another\'s end lost', real(0, 1, { 1: { sent: (_, i) => i < late, short: true }, 3: { lost: true } }), unsent],
    ['a hand-off with no sender, a later one of its sender\'s taken', real(0, 1, { 1: { sent: (_, i) => i !== early, lost: true } }), unsent],
  )
  for (const [name, tr, want] of reds) {
    if (want === null) assert.equal(tr.threads().red, null, name)
    else assert.match(tr.threads().red ?? 'green', want, name)
  }

  // The last write a server's thread sealed that another server answered: its seal and what follows
  // it lost with that tape's end passes by rule 1; with the tape whole it is red.
  const sealed = none.writes().map((w) => follow(none, w)).filter((p) => isDone(none, p) && p.seals.length === 1 && p.answers[0]?.s !== p.seals[0]?.s)
  const ledTerm = (p: Path): string => `${p.seals[0]?.group}/${p.seals[0]?.term}/${p.seals[0]?.s}/${p.seals[0]?.l}`
  // After another seal of its term, so its leader is known; and the last such of its thread.
  const q = sealed.sort((a, b) => (a.seals[0]?.n ?? 0) - (b.seals[0]?.n ?? 0)).findLast((p) => sealed.some((o) => ledTerm(o) === ledTerm(p) && (o.seals[0]?.n ?? 0) < (p.seals[0]?.n ?? 0))) as Path
  assert.ok(q !== undefined, 'a write sealed on one server and answered on another')
  const seal = q.seals[0] as Path['seals'][number]
  const cutAt = (x: { bytes: Uint8Array }): boolean => new DataView(x.bytes.buffer, x.bytes.byteOffset, x.bytes.byteLength).getUint32(1, true) < seal.n
  const gone = real(seal.s, seal.l, { [seal.k]: { sent: cutAt, lost: true } })
  const found1 = (tr: Trace): Path => follow(tr, tr.writes().find((w) => w.id === q.w.id) as Path['w'])
  assert.deepEqual(sealLost(gone, found1(gone)), { s: seal.s, l: seal.l, k: seal.k, group: seal.group, term: seal.term })
  assert.equal(check(gone, found1(gone)), null)
  const kept = real(seal.s, seal.l, { [seal.k]: { sent: cutAt } })
  assert.equal(sealLost(kept, found1(kept)), null, 'no seal is lost from a tape that kept its end')
  assert.match(check(kept, found1(kept)) ?? 'green', /: its ask: no batch proposed holds it$/)
  const beside = real(seal.s, seal.l, { [seal.k]: { sent: cutAt }, 0: { lost: true } })
  assert.match(check(beside, found1(beside)) ?? 'green', /: its ask: no batch proposed holds it$/, 'the front\'s lost end holds no seal')
  // Nor does the debugger name a thread that took a copy it never answered, unless its tape lost its end (rule 2).
  const quiet = (k: number): Path => ({ ...found1(beside), arrivals: [{ ...(q.arrivals[0] as Path['arrivals'][number]), s: seal.s, l: seal.l, k, ask: 2 ** 39 }] })
  assert.deepEqual(lostOf(beside, quiet(0))?.lives, [{ s: seal.s, l: seal.l, k: 0 }])
  assert.deepEqual(lostOf(beside, quiet(seal.k))?.lives, [])
})

test('a frame in its pointer form is walked past an APPEND\'s context and config changes too, and one taken in part has its list\'s places', () => {
  const APPEND = 0x12, CONTEXT = 1 << 4
  const u32 = (n: number): number[] => [n & 255, (n >> 8) & 255, (n >> 16) & 255, n >>> 24]
  const message = (verb: number, flags: number, len: number, body: number[]): number[] => [verb, flags, ...u32(len), ...body]
  const fields = new Array<number>(67).fill(7)
  // An `APPEND` of one entry, its batch of 500 bytes left out; a heartbeat with 8 bytes of context, which has no batch; an `ASK`.
  const entry = [...fields, 1, ...new Array<number>(9).fill(9)]
  const beat = message(APPEND, CONTEXT, 67 + 1 + 1 + 8, [...fields, 0, 8, ...new Array<number>(8).fill(5)])
  const ask = message(ASK, 0, 3, [1, 2, 3])
  const head = new Array<number>(12).fill(0)
  const want = [{ verb: ASK, flags: 0, body: Uint8Array.from([1, 2, 3]), place: 2 }]
  assert.deepEqual(messagesOf(Uint8Array.from([...head, ...message(APPEND, 0, entry.length + 500, entry), ...beat, ...ask]), true), want)
  // Of a frame taken in part the messages taken alone are there, each at its place on the list.
  const frame = Uint8Array.from([...head, ...message(APPEND, 0, entry.length + 500, entry), ...ask])
  assert.deepEqual(messagesOf(frame, true, [1, 6]), [{ ...want[0], place: 6 }])
  // In the plain form an `APPEND`'s batch is in it, and it is walked by its length.
  const kept = message(APPEND, 0, entry.length + 500, [...entry, ...new Array<number>(500).fill(3)])
  assert.deepEqual(messagesOf(Uint8Array.from([...head, ...kept, ...beat, ...ask]), false, [0, 2, 3]), [{ ...want[0], place: 3 }])
  // An incarnation of 300 takes two bytes, and a member change's kind and peer id follow its type;
  // its batch of 500 bytes left out.
  const wide = [...fields.slice(0, 18), 0xac, 0x02, ...fields.slice(19), 2, ...new Array<number>(8).fill(9), 2, 3,
    ...new Array<number>(8).fill(9), ...new Array<number>(8).fill(9), 1]
  assert.deepEqual(messagesOf(Uint8Array.from([...head, ...message(APPEND, 0, wide.length + 500, wide), ...ask]), true), [{ ...want[0], place: 1 }])
  // Growth's joint change, a count of 2 then a kind and a peer id for each, and Raft's leave of it, a count of 0,
  // each in an `APPEND` of its own before a batch, so a wrong step past either loses the ask after.
  const term = new Array<number>(8).fill(9), change = [0, ...new Array<number>(8).fill(6)]
  const joint = [...fields, 2, ...term, 3, 2, ...change, ...change, ...term, 1]
  const leave = [...fields, 2, ...term, 3, 0, ...term, 1]
  const both = [...message(APPEND, 0, joint.length + 900, joint), ...message(APPEND, 0, leave.length + 900, leave)]
  assert.deepEqual(messagesOf(Uint8Array.from([...head, ...both, ...ask]), true), [{ ...want[0], place: 2 }])
})

test('what only a server says is read, a member\'s PING and what a directory is told, and a flag or a verb no page names is still refused', () => {
  // A whole frame of one message of 8 bytes, its verb and flags set after the seal and its checksum made again.
  const frame = (verb: number, flags: number): Uint8Array => {
    const w = new Writer()
    beginFrame(w)
    const at = beginMessage(w, PING, 0)
    for (let k = 1; k <= 8; k++) w.u8(k)
    endMessage(w, at)
    sealFrame(w)
    const b = w.bytes().slice()
    b[HEAD] = verb
    b[HEAD + 1] = flags
    new DataView(b.buffer).setUint32(8, crcUpdate(crc32(b, 0, 8), b, HEAD, b.length), true)
    return b
  }
  // SHAPES 7.2 field 2: bit 2 the disk full, bit 3 the stop drained, beside bits 0 and 1. SHAPES 11.1: 0x05 `ANNOUNCE`, 0x06 `WITHDRAW`.
  for (const [verb, flags] of [[PING, 0b0100], [PING, 0b1000], [PING, 0b1101], [0x05, 0], [0x06, 0]] as const) {
    assert.deepEqual(messagesOf(frame(verb, flags)), [{ verb, flags, body: Uint8Array.from([1, 2, 3, 4, 5, 6, 7, 8]), place: 0 }], `verb ${verb} flags ${flags}`)
  }
  assert.throws(() => messagesOf(frame(PING, 0b10000)), /BadFlags/)
  assert.throws(() => messagesOf(frame(0x0a, 0)), /BadVerb/)
})

for (const threads of THREADS) test(`hop 9 on derive seed 1: the deriver's take, its marked write, that write's record and its answer, under ${threads}`, async (t) => {
  const r = runner(t, threads)
  const sim = new Sim(module)
  let tr: Trace
  try {
    await r.load()
    tr = (await seedTrace(r, sim, 'derive', 1)).tr
  } finally {
    r.close()
  }
  assert.equal(checkTrace(tr).red, null)
  const found = (h: Hop[], what: RegExp): boolean => h.some((x) => x.t !== null && what.test(x.what))
  let whole = 0
  for (const w of tr.writes()) {
    const p = follow(tr, w)
    if (!isDone(tr, p) || !w.label.includes(' orders/')) continue
    const h = p.deriver as Hop[]
    if (found(h, /^the deriver takes its batch/) && found(h, /^its marked write goes down/) && found(h, /^its record in totals, /) && found(h, /^its answer: done/)) whole++
  }
  assert.ok(whole > 0, 'an orders write with every part of hop 9')
  const totals = tr.writes().map((w) => follow(tr, w)).find((x) => isDone(tr, x) && x.w.label.includes(' totals/'))
  assert.ok(totals !== undefined, 'a totals write done')
  assert.deepEqual(totals.deriver, ['the write is to totals, not the deriver\'s source'])
})

test('the lines, the page, --write and the command', async (t) => {
  const dir = scratch(t)
  const r = runner(t, 'group', dir)
  const sim = new Sim(module)
  let tr: Trace, line: string, trace: SeedTrace
  try {
    await r.load()
    ;({ tr, line, trace } = await seedTrace(r, sim, 'base', 1))
  } finally {
    r.close()
  }
  // The default: the first client write the history answers done.
  const w = pick(tr, null)
  assert.match(w.label, /^client \d's write \d+, (write|cas) (orders|totals)\/p\d+ = /)
  assert.equal(w.told?.type, 'ok')
  assert.match(pick(tr, '3:2').label, /^client 3's write 2, /)
  assert.match(pick(tr, 's0:1').label, /^server 0's own write 1, to (orders|totals|#sessions)$/)
  assert.throws(() => pick(tr, 'x'), /--write is /)
  assert.throws(() => pick(tr, '3:9999'), /client 3 has no write 9999/)
  const lines = text(tr, follow(tr, w))
  assert.match(lines[0] as string, /^view base-1: config base seed 1$/)
  // A place on a group's thread names it, and one on the front does not.
  assert.equal(whereOf({ s: 0, l: 1, k: 0 }), 'server 0 life 1')
  assert.ok(lines.some((l) => /  server \d life \d+ thread \d+  judged and sealed in a batch/.test(l)))
  assert.ok(lines.some((l) => / the call \(its invoke line\)  -$/.test(l)))
  assert.ok(lines.some((l) => /judged and sealed in a batch of group \d, committed at index \d+  \d+:\d+$/.test(l)))
  assert.ok(lines.some((l) => /the answer: an ANSWER on link \d+ to ask \d+, code 0  \d+:\d+$/.test(l)))
  assert.ok(lines.some((l) => /  no deriver: base runs none  -$/.test(l)))
  assert.equal(hops(tr, follow(tr, w)).length, lines.length - 2)
  const html = page(['a <b> & "c"'])
  assert.match(html, /^<!DOCTYPE html>\n/)
  assert.ok(html.includes('a &lt;b&gt; &amp; &quot;c&quot;') && !/<script|src=|href=/.test(html))
  // The command, on the trace as `--keep` writes it.
  const at = writeTrace(dir, 'base', 1, line, trace)
  const run = (args: string[]): { code: number | null, out: string } => {
    const x = spawnSync(process.execPath, [path.join(ROOT, 'world', 'view.ts'), ...args], { encoding: 'utf8', env: { ...process.env, FERO_WASM: wasm } })
    return { code: x.status, out: x.stdout + x.stderr }
  }
  let c = run(['--check', at])
  assert.equal(c.code, 0, c.out)
  assert.match(c.out, /^ok view: 1 traces, \d+ writes$/m)
  const file = path.join(dir, 'view.html')
  c = run([at, '--write', '3:1', '--html', file])
  assert.equal(c.code, 0, c.out)
  assert.match(c.out, /^the write: client 3's write 1, /m)
  assert.ok(readFileSync(file, 'utf8').includes('the write: client 3\'s write 1, '))
})
