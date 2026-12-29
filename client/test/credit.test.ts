// A link's credit, the client's half (spec/SURFACE.md 5.19 picks 1, 5 and 6; `subscribe.17`,
// `.19`, `.33`, `.34`): its window before its first `SUB`, the bytes of `flow`'s messages freed
// once their frame's fold has returned, sinks included, and sent once a quarter of W waits or at a
// tick that finds no free since the one before, a left subscription's late messages freed
// as they are dropped, a new link at the whole window, and a picture on a live subscription folded
// as one change a row. C1 to C4.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { CREDIT_AT, type Drained, WINDOW } from '../src/link.ts'
import { TICK_MS } from '../src/live.ts'
import { AGAIN_MS } from '../src/net.ts'
import { CREDIT, DELTA, END, MESSAGE_HEAD, SNAP, readFrame } from '../src/codec/frame.ts'
import { END_CODE } from '../src/codec/code.ts'
import { readCredit } from '../src/codec/flow.ts'
import { switchAllOn, switchOff } from '../src/rule.ts'
import { versionText } from '../src/codec/version.ts'
import { Script, keyIn, settle, type Any, type ServerSub } from './script.ts'
import { J, K, M, X, change, deltaOn, go, keeper, placeOf, slot, start, whole } from './reading.ts'

/** The CREDITs a drain the test made itself put on `link`, read back. */
const creditsIn = (d: Drained, link: number): number[] =>
  d.frames.filter((f) => f.link === link).flatMap((f) => readFrame(f.bytes).messages.filter((m) => m.verb === CREDIT).map((m) => readCredit(m.body).bytes))

/** The bytes the CREDITs on `link` gave, from the `n`-th on. */
const creditsOn = (s: Script, link: number, n = 0): number[] => s.credits.filter((c) => c.link === link).slice(n).map((c) => c.bytes)

const sum = (xs: readonly number[]): number => xs.reduce((n, x) => n + x, 0)

/** The bytes of `flow`'s messages in a frame, each from its verb to its end, as the server counts them. */
const flowBytes = (bytes: Uint8Array): number =>
  sum(readFrame(bytes).messages.filter((m) => m.verb === SNAP || m.verb === DELTA || m.verb === END).map((m) => MESSAGE_HEAD + m.body.length))

/** Keeps each frame the script gives the client, with its link. */
const wrap = (s: Script): { link: number, bytes: Uint8Array }[] => {
  const kept: { link: number, bytes: Uint8Array }[] = []
  const c = s.client as Any
  const real = c.deliver.bind(c)
  c.deliver = (link: number, bytes: Uint8Array): void => {
    kept.push({ link, bytes })
    real(link, bytes)
  }
  return kept
}

/** A string value of `n` bytes' text. */
const big = (n: number): string => 'x'.repeat(n)

/** Two ticks: the first finds the frees since the tick before, the second none, so what waits goes. */
const quiet = (s: Script): void => {
  s.tick(TICK_MS)
  s.tick(TICK_MS)
}

// ---- C1: the window, and SUBs from 1 ----

test('C1: a link\'s first CREDIT is its window, 2 MiB, before its first SUB; SUBs are numbered from 1 and the window goes once a link; a link with no SUB sends none (subscribe.33)', async () => {
  assert.equal(WINDOW, 2 * 1024 * 1024, 'W is FRAME_BUDGET, 2 MiB')
  const { s, f } = await start()
  assert.equal(s.credits.length, 0, 'the open\'s hints go on a link with no CREDIT')
  f.data.connect()
  f.data[K].connect()
  await settle()
  const links = [...new Set(s.subs.map((x) => x.link))]
  assert.ok(links.length > 0)
  for (const link of links) {
    const [first] = s.credits.filter((c) => c.link === link)
    assert.deepEqual(first && [first.bytes, first.subs], [WINDOW, 0], `link ${link}: its window, before its first SUB`)
    assert.equal(s.credits.filter((c) => c.link === link && c.bytes === WINDOW).length, 1, 'one window a link')
    const numbers = s.subs.filter((x) => x.link === link).map((x) => x.sub.sub)
    assert.deepEqual(numbers, numbers.map((_, i) => i + 1), `link ${link}: SUBs from 1`)
  }
  // A frame for sub 0, which names the link and no subscription, closes the link.
  const link = links[0] as number
  s.end(link, { sub: 0, code: END_CODE, where: null, earliest: null })
  await go(s)
  assert.ok(s.closed.includes(link), 'sub 0 is no subscription of the link')
})

test('C1: with `subscribe.33` off a link puts no window, and its frees put no CREDIT either: a first CREDIT would be taken as its window', async (t) => {
  // A run that switches a rule off itself (RULE_OFF, tools/bite.mjs) keeps it off for the file.
  if ((process.env.RULE_OFF ?? '') !== '') { t.skip('a rule is off for the run'); return }
  switchOff('subscribe.33')
  try {
    const { s, f } = await start()
    s.auto.deltas = false
    f.data.connect()
    await settle()
    const ss = whole(s, 0)
    deltaOn(s, ss, [[slot(K), 1]], [change(K, 1, 'a')])
    await go(s)
    assert.deepEqual(creditsOn(s, ss.link), [], 'no CREDIT on the link')
    assert.deepEqual(s.faults, [])
  } finally {
    switchAllOn()
  }
})

// ---- C2: a free after the fold and its sinks, at a quarter of W or a quiet tick ----

test('C2: a message\'s bytes are freed once its frame\'s fold has returned, sinks included; a drain, inside a fold too, sends a CREDIT of what was freed before it once a quarter of W waits, and a tick that finds no free since the one before sends the rest (subscribe.17)', async () => {
  assert.equal(CREDIT_AT, WINDOW / 4, 'a quarter of W')
  const { s, f } = await start()
  const frames = wrap(s)
  s.auto.deltas = false
  const inside: number[][] = []
  let ss: ServerSub | null = null
  // The sink drains the client itself, as a slow sink would have it drained: what is freed then.
  const h = f.data.connect(() => { if (ss !== null) inside.push(creditsIn(s.client.drain(), ss.link)) })
  await h.ready
  await settle()
  ss = whole(s, 0)
  const link = ss.link
  // The picture's few bytes go at the quiet tick, before what is counted here.
  quiet(s)
  const had = creditsOn(s, link).length
  const last = (): number => flowBytes((frames.at(-1) as { bytes: Uint8Array }).bytes)
  // A: one DELTA of 600 KB, past a quarter of W. Inside its sink nothing of it is freed; after, all of it.
  deltaOn(s, ss, [[slot(K), 1]], [change(K, 1, big(600_000))])
  await go(s)
  const A = last()
  assert.ok(A > CREDIT_AT && A < WINDOW)
  assert.deepEqual(inside, [[]], 'no CREDIT while its frame\'s fold runs')
  assert.deepEqual(creditsOn(s, link, had), [A], 'after the fold, every byte of its messages')
  // A2, B and C come with no drain between them but their sinks'. Inside A2's sink nothing is
  // freed; inside B's, A2's bytes go; inside C's, B's few bytes wait, and after C too, for a tick.
  s.drive = false
  deltaOn(s, ss, [[slot(K), 2]], [change(K, 2, big(600_001))])
  s.flush()
  const A2 = last()
  deltaOn(s, ss, [[slot(K), 3]], [change(K, 3, 'b')])
  s.flush()
  const B = last()
  deltaOn(s, ss, [[slot(K), 4]], [change(K, 4, 'c')])
  s.flush()
  const C = last()
  assert.deepEqual(inside.slice(1), [[], [A2], []], 'inside each sink: what the fold before it freed, once a quarter of W')
  s.turn()
  assert.deepEqual(creditsOn(s, link, had + 1), [], 'the drain after: the few bytes wait')
  s.drive = true
  s.tick(TICK_MS)
  assert.deepEqual(creditsOn(s, link, had + 1), [], 'a tick that finds frees since the one before sends none')
  s.tick(TICK_MS)
  assert.deepEqual(creditsOn(s, link, had + 1), [B + C], 'a tick that finds none since the one before: the rest')
  quiet(s)
  assert.deepEqual(creditsOn(s, link, had + 1), [B + C], 'and nothing more while nothing is freed')
  assert.deepEqual(s.faults, [])
})

test('C2: a busy link sends a CREDIT a quarter of W, not one a drain: 40 DELTAs of 20 KB, each drained alone with a tick between, send one CREDIT once their bytes pass a quarter of W, and the rest at the first quiet tick (subscribe.17)', async () => {
  const { s, f } = await start()
  const frames = wrap(s)
  s.auto.deltas = false
  f.data.connect()
  await settle()
  const ss = whole(s, 0)
  const link = ss.link
  quiet(s)
  const had = creditsOn(s, link).length
  const sizes: number[] = []
  for (let i = 0; i < 40; i++) {
    const from = frames.length
    deltaOn(s, ss, [[slot(K), i + 1]], [change(K, i + 1, big(20_000))])
    await go(s)
    sizes.push(sum(frames.slice(from).filter((x) => x.link === link).map((x) => flowBytes(x.bytes))))
    // A tick between frees: each finds frees since the one before, so none of them sends.
    s.tick(TICK_MS)
  }
  let n = 0
  let upTo = 0
  while (upTo < CREDIT_AT) upTo += sizes[n++] as number
  assert.ok(n > 1 && n < 40, 'a quarter of W takes several of them')
  assert.deepEqual(creditsOn(s, link, had), [upTo], 'one CREDIT, at the drain that passed a quarter of W')
  quiet(s)
  assert.deepEqual(creditsOn(s, link, had), [upTo, sum(sizes) - upTo], 'the rest at the quiet tick')
  assert.deepEqual(s.faults, [])
})

// ---- C3: a left subscription's late messages, and a new link ----

test('C3: a subscription that leaves a server leaves no credit there: its late messages are freed as they are dropped (subscribe.19)', async () => {
  const { s, f } = await start()
  const frames = wrap(s)
  s.auto.deltas = false
  f.data.connect()
  await settle()
  const ss = whole(s, 0)
  const link = ss.link
  // A gap: it sends END and leaves; the server's DELTAs sent before the END reached it come late.
  deltaOn(s, ss, [[slot(K), 2]], [change(K, 2, 'gap')])
  await go(s)
  assert.ok(s.ends.some((e) => e.link === link && e.end.sub === ss.sub.sub), 'it left')
  quiet(s)
  const had = creditsOn(s, link).length
  deltaOn(s, ss, [[slot(K), 3]], [change(K, 3, 'late')])
  deltaOn(s, ss, [[slot(J), 1]], [change(J, 1, 'late too')])
  await go(s)
  const late = flowBytes((frames.at(-1) as { bytes: Uint8Array }).bytes)
  quiet(s)
  assert.deepEqual(creditsOn(s, link, had), [late], 'the late messages\' bytes are freed')
  assert.equal(s.client.reads.held('orders').includes(J), false, 'and the messages dropped')
  assert.deepEqual(s.faults, [])
})

test('C3: a link that ends takes its credit with it; a new link, to another member or to one a link went to before, starts with the whole W before its first SUB (subscribe.19, .33)', async () => {
  const { s, f } = await start()
  const frames = wrap(s)
  f.data.connect()
  await settle()
  // Three times: a frame folded on the whole's link of group 0, which is lost before the drain
  // that would free its bytes; the subscription goes on at another link.
  const unfreed = new Map<number, number>()
  const gone: number[] = []
  for (let round = 0; round < 3; round++) {
    const link = whole(s, 0).link
    // What was freed before goes at the quiet tick; the round's frame alone is lost unfreed.
    quiet(s)
    s.drive = false
    const from = frames.length
    s.put({ [K]: { n: round } })
    for (const x of frames.slice(from)) unfreed.set(x.link, (unfreed.get(x.link) ?? 0) + flowBytes(x.bytes))
    assert.ok((unfreed.get(link) ?? 0) > 0, 'a frame on the link, folded')
    s.drop(link)
    gone.push(link)
    s.drive = true
    s.tick(AGAIN_MS)
    await settle()
  }
  s.put({ [K]: { n: 'last' } })
  await settle()
  quiet(s)
  const links = [...new Set(s.subs.map((x) => x.link))]
  assert.ok(links.length >= 4, 'four links carried the whole')
  for (const link of links) {
    const credits = s.credits.filter((c) => c.link === link)
    assert.deepEqual(credits.slice(0, 1).map((c) => [c.bytes, c.subs]), [[WINDOW, 0]], `link ${link}: the whole W, before its first SUB`)
    const came = sum(frames.filter((x) => x.link === link).map((x) => flowBytes(x.bytes)))
    assert.equal(sum(credits.slice(1).map((c) => c.bytes)), came - (unfreed.get(link) ?? 0), `link ${link}: what it freed is what came to it, but what came before it was lost`)
  }
  const last = whole(s, 0)
  assert.ok(!gone.includes(last.link) && gone.some((l) => s.address(l) === last.address), 'the last link goes to an address a lost link went to')
  assert.deepEqual(s.faults, [])
})

// ---- C4: a picture on a live subscription ----

test('C4: a picture on a live subscription, a skip\'s, is folded as one change a row: rows whose version differs are put, those gone removed, the rest kept; then DELTAs go on from its place (subscribe.34)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  s.put({ [J]: { n: 2 } })
  s.put({ [M]: { n: 3 } })
  s.put({ [X]: { n: 4 } })
  const k = keeper()
  const h = f.data.connect(k.fn)
  await h.ready
  await settle()
  s.put({ [K]: { n: 5 } })
  await settle()
  const ss = whole(s, 0)
  const j = h.value[J]
  const before = k.got.length
  const book = s.book()
  const N = keyIn(0, 3)
  s.auto.deltas = false
  // The fresh picture, in two parts on the same number: K at a newer version, J as it was, N new, M gone.
  s.snap(ss.link, { sub: ss.sub.sub, first: true, last: false, place: null, rows: [{ key: [K], version: { epoch: 0, seq: 9 }, value: { n: 9 } }, { key: [J], version: book.rows.get(J)!.version, value: { n: 2 } }] })
  await go(s)
  assert.equal(k.got.length, before, 'nothing before the last part')
  const place = placeOf(s, 0, { [slot(K)]: 9, [slot(N)]: 1, [slot(M)]: (book.seq.get(slot(M)) ?? 0) + 1 })
  s.snap(ss.link, { sub: ss.sub.sub, first: false, last: true, place, rows: [{ key: [N], version: { epoch: 0, seq: 1 }, value: { n: 6 } }] })
  await go(s)
  assert.deepEqual(s.faults, [])
  assert.equal(k.got.length, before + 1, 'one change')
  const c = k.got.at(-1)!.c
  assert.deepEqual(c.diff.map((e: Any) => [e.type, e.key]).sort(), [['add', N], ['remove', M], ['update', K]].sort(), 'one entry a row that changed')
  assert.deepEqual(h.value[K], { n: 9 }, 'the newer version, not the one held')
  assert.equal((await f.data[K].get({ version: true })).version, versionText(0, 9))
  assert.equal(h.value[J], j, 'an unchanged row keeps its object')
  assert.deepEqual(Object.keys(h.value).sort(), [J, K, N, X].sort())
  // A DELTA at the picture's place is dropped; the next is taken.
  deltaOn(s, ss, [[slot(K), 9]], [change(K, 9, { n: 'old' })])
  await go(s)
  deltaOn(s, ss, [[slot(K), 10]], [change(K, 10, { n: 10 })])
  await go(s)
  assert.deepEqual(h.value[K], { n: 10 })
  assert.equal(k.got.length, before + 2)
  assert.deepEqual(s.faults, [])
})

test('C4: a DELTA inside a live subscription\'s picture closes the link, as one before a first picture does', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  f.data.connect()
  await settle()
  const ss = whole(s, 0)
  s.snap(ss.link, { sub: ss.sub.sub, first: true, last: false, place: null, rows: [{ key: [K], version: { epoch: 0, seq: 1 }, value: { n: 1 } }] })
  deltaOn(s, ss, [[slot(K), 2]], [change(K, 2, 2)])
  await go(s)
  assert.ok(s.closed.includes(ss.link))
})
