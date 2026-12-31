// What a life's kernel threads had between them, on tapes made by hand (spec/SHELL.md 2.15): two
// threads that each hold a group of `orders` and one of `stock` (spec/SHELL.md 2.15), or a thread a
// group. A hand-off of one resource passed over before a later one of the other; one to every
// thread (a lapse) that no thread took, and the thread that takes one it never should; an ask of
// one resource missing beside the other's; one frame a thread takes in two parts; one sub number on
// two resources; and an ask that makes several records. And the picture that holds a write
// (spec/RECORDER.md 2.10, "A picture holds a write by its place"). A seed's world makes few of
// these, and which is its draws', so each is made here and each planted fault is red by its words.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { HEADER, TAPE } from '../tape.ts'
import { follow } from '../follow.ts'
import { type LifeIn, Trace } from '../trace.ts'
import { checkTrace } from '../view.ts'
import { type Ask, type AskItem, putAsk } from '../../client/src/codec/ask.ts'
import { PARTITION, STATE, WHOLE, putSub } from '../../client/src/codec/flow.ts'
import { HEAD, MESSAGE_HEAD, beginFrame, readFrame, sealFrame } from '../../client/src/codec/frame.ts'
import { putHello } from '../../client/src/codec/link.ts'
import { Writer } from '../../client/src/codec/num.ts'
import { type Body, type LogRecord } from '../../client/src/codec/record.ts'
import { slotOfStep } from '../../client/src/codec/slot.ts'
import { type SnapOut, putAnswer, putBatch, putDelta, putPing, putSnap } from '../../client/test/server-half.ts'

const { frame: FRAME, tick: TICK, linkUp: LINK_UP, digest: DIGEST, hand: HAND, part: PART } = TAPE
/** A batch sealed, and a group's facts of it: on the leader's disk, committed and applied (the sent view's words). */
const SEALED = 2, APPENDED = 3, COMMITTED = 4, APPLIED = 5
/** Where a step's hand-off goes: a group's thread, or every one (the sent view's words). */
const ONE = 1, ALL = 2
/** A client's link, and another. */
const LINK = 5, OTHER = 6

const u = (bytes: number, n: number | bigint): number[] => Array.from({ length: bytes }, (_, i) => Number((BigInt(n) >> BigInt(8 * i)) & 255n))
const varint = (n: number): number[] => (n < 128 ? [n] : [(n & 127) | 128, ...varint(n >> 7)])
const written = (put: (w: Writer) => void): Uint8Array => {
  const w = new Writer(256)
  put(w)
  return w.copy()
}

interface Sent { readonly to: number, readonly resource: number, readonly group: number, readonly body: readonly number[] }
/** What a step did with a batch of group `group`, by its kind; its `index` but where it is sealed, its bytes where it is sealed or applied. */
interface Did { readonly kind: number, readonly resource: Uint8Array, readonly group: number, readonly index: number, readonly bytes: Uint8Array }
/** One input of a thread, and what its step handed on, did with a batch, or sent. */
interface Step { readonly kind: number, readonly body: Iterable<number>, readonly hands?: readonly Sent[], readonly did?: readonly Did[], readonly frames?: readonly { link: number, bytes: Uint8Array }[] }

const tick = (ms: number, hands: readonly Sent[] = []): Step => ({ kind: TICK, body: [...u(8, ms * 1e6), ...u(8, 1_000_000 + ms)], hands })
const taken = (body: readonly number[]): Step => ({ kind: HAND, body })
/** A group's open, form 10: the resource number, the group, the id (SHAPES 10.4) and the name. */
const open = (number: number, group: number, name: string): Step => taken([10, 1, number, ...u(2, group), ...new Array<number>(16).fill(number), name.length, ...Buffer.from(name)])
/** A leader known, form 1: of a group, in a term. */
const leader = (number: number, group: number, term: number): Sent => ({ to: ONE, resource: number, group: 1 - group, body: [1, number, ...new Array<number>(16).fill(number), ...u(2, group), term, 1] })
/** A lapse of one session: coming (form 2), or applied (form 7). */
const lapse = (form: 2 | 7, session = 9): Sent => ({ to: ALL, resource: 1, group: 0, body: [form, 1, 1, ...u(8, session), ...(form === 7 ? [1] : [])] })

/** One server life of a real run made of its threads' steps; `lost` names the threads whose tapes lost their ends. */
const life = (threads: readonly (readonly Step[])[], { shared = true, lost = [] }: { shared?: boolean, lost?: readonly number[] } = {}): Trace => {
  const event = (kind: number, body: Iterable<number>): number[] => {
    const b = [...body]
    return [kind, ...varint(b.length), ...b]
  }
  const x: LifeIn = {
    l: 1,
    shared,
    threads: threads.map((steps, k) => ({ k, tape: Uint8Array.from([...new Array<number>(HEADER).fill(0), ...steps.flatMap((s) => event(s.kind, s.body)), ...(lost.includes(k) ? [] : event(DIGEST, [...u(8, 63), ...u(8, 0)]))]) })),
    views: () => ({
      lines: new Uint8Array(0),
      end: null,
      sent: threads.map((steps) => Uint8Array.from(steps.flatMap((s, i) => [
        ...(s.hands ?? []).flatMap((h) => [6, ...u(4, i + 1), h.to, ...u(8, h.resource), ...u(2, h.group), ...u(4, h.body.length), ...h.body]),
        ...(s.did ?? []).flatMap((d) => [d.kind, ...u(4, i + 1), ...d.resource, ...u(2, d.group), ...(d.kind === SEALED ? [] : u(8, d.index)), ...(d.kind === SEALED || d.kind === APPLIED ? [...u(4, d.bytes.length), ...d.bytes] : [])]),
        ...(s.frames ?? []).flatMap((f) => [1, ...u(4, i + 1), ...u(4, f.link), ...u(4, f.bytes.length), ...f.bytes]),
      ]))),
    }),
  }
  return new Trace('made', { run: null, history: undefined, servers: [[x]] })
}

/** A thread's Ticks every 10 ms, `from` to `to`. */
const ticks = (from: number, to: number): Step[] => Array.from({ length: (to - from) / 10 + 1 }, (_, i) => tick(from + 10 * i))
/** The front, which holds no group. */
const FRONT = ticks(0, 200)
/** Thread 1 or 2 as it starts: a group of `orders` (number 1) and one of `stock` (2) on it. */
const start = (k: 1 | 2): Step[] => [tick(0), open(1, k - 1, 'orders'), open(2, k - 1, 'stock'), ...ticks(10, 30)]

const rows = (of: readonly [string, Trace, RegExp | null][]): void => {
  for (const [name, tr, want] of of) {
    if (want === null) assert.equal(tr.threads().red, null, name)
    else assert.match(tr.threads().red ?? 'green', want, name)
  }
}

test('a hand-off between two threads that share several resources: passed over behind the other resource\'s, never taken, or not yet', () => {
  const [orders, stock] = [leader(1, 0, 3), leader(2, 0, 3)]
  const sender = [...start(1), tick(40, [orders, stock]), ...ticks(50, 80)]
  const with2 = (...steps: Step[]): Trace => life([FRONT, sender, [...start(2), ...steps]])
  const later = /^a hand-off of form 1: server 0 life 1 thread 1 sent it to thread 2 at input 7, which never took it and took a later one$/
  const on = /^a hand-off of form 1: server 0 life 1 thread 1 sent it to thread 2 at input 7, which never took it and stepped on$/
  const both = with2(tick(40), taken(orders.body), taken(stock.body), ...ticks(50, 90))
  assert.equal(both.threads().hands, 2)
  rows([
    ['both taken', both, null],
    ['the first passed over', with2(tick(40), taken(stock.body), ...ticks(50, 90)), later],
    ['the last never taken', with2(tick(40), taken(orders.body), ...ticks(50, 90)), on],
    // The sender's next Tick is at 50: the receiver's first Tick after it may end a pass that began before.
    ['the receiver\'s tape at its end one Tick after', with2(...ticks(40, 60)), null],
    ['two Ticks after', with2(...ticks(40, 70)), on],
  ])
})

test('a lapse goes to every thread the sender knows: one that never took it is red, and so is one that took what it is never sent', () => {
  for (const form of [2, 7] as const) {
    const x = lapse(form)
    const sender = [...start(1), tick(40, [x]), ...ticks(50, 100)]
    const took = [...start(2), tick(40), taken(x.body), ...ticks(50, 100)]
    const on = (k: number, how: string): RegExp => new RegExp(`^a hand-off of form ${form}: server 0 life 1 thread 1 sent it to thread ${k} at input \\d+, which never took it and ${how}$`)
    const unsent = (k: number): RegExp => new RegExp(`^a hand-off of form ${form}: server 0 life 1 thread ${k} took it at input \\d+, and no thread sent it$`)
    /** Thread 3, made at `at` for a group of a third resource. */
    const third = (at: number, ...steps: Step[]): Step[] => [tick(at), open(3, 0, 'more'), ...steps]
    const again = lapse(form, 11)
    const twice = [...start(1), tick(40, [x]), tick(50, [again]), ...ticks(60, 100)]
    const [far, off] = [[...FRONT], start(2)]
    rows([
      ['taken by the other thread, and the front told nothing', life([far, sender, took]), null],
      ['never taken', life([far, sender, [...off, ...ticks(40, 100)]]), on(2, 'stepped on')],
      ['the first of two passed over', life([far, twice, [...off, tick(50), taken(again.body), ...ticks(60, 100)]]), on(2, 'took a later one')],
      ['the second of two never taken', life([far, twice, [...off, tick(40), taken(x.body), ...ticks(50, 100)]]), on(2, 'stepped on')],
      ['the sender took its own', life([far, [...sender, taken(x.body)], took]), unsent(1)],
      // Under a thread a group, `#sessions`' other thread steps the same for itself.
      ['a thread a group: the resource\'s other thread', life([far, sender, took], { shared: false }), unsent(2)],
      ['a thread a group: the resource\'s other thread told nothing', life([far, sender, [...off, ...ticks(40, 100)]], { shared: false }), null],
      ['a thread a group: another resource\'s thread', life([far, sender, [...off, ...ticks(40, 100)], third(0, ...ticks(10, 100))], { shared: false }), on(3, 'stepped on')],
      // A thread made while it went out, and one the sender had two Ticks to hear of.
      ['a thread made at the send', life([far, sender, took, third(30, ...ticks(40, 100))]), null],
      ['a thread made well before', life([far, sender, took, third(0, ...ticks(10, 100))]), on(3, 'stepped on')],
      ['a thread made at the send, which the sender handed something before', life([far, twice, [...took.slice(0, -5), taken(again.body), ...ticks(60, 100)], third(40, taken(x.body), ...ticks(50, 100))]), on(3, 'stepped on')],
    ])
  }
})

/** A resource's id in these hand-made lives: its name's bytes, padded to 16. */
const id = (name: string): Uint8Array => new TextEncoder().encode(name.padEnd(16, '.'))
/** The `n`-th key of a group. */
const keyOf = (group: number, n = 0): string => {
  for (let i = 0, at = 0; ; i++) if ((slotOfStep(`r${i}`) >= 2048 ? 1 : 0) === group && at++ === n) return `r${i}`
}
const ask = (number: number, name: string, group: number, more: Partial<Ask> = {}) => (w: Writer): void => putAsk(w, {
  ask: number, kind: 'write', resource: id(name), check: { name, version: 1, incarnation: 0 }, numbers: { stream: 77n, number, floor: number, before: 0 }, copy: 0, callId: number, timeLeft: 5000, stage: 0, rows: [], path: [],
  item: { kind: 'write', write: { change: { type: 'update', rows: [keyOf(group)], path: [], at: null, value: 1 }, guard: { kind: 'none' } } }, call: null, ...more,
})
const frame = (...ms: ((w: Writer) => void)[]): Uint8Array => written((w) => {
  beginFrame(w)
  for (const m of ms) m(w)
  sealFrame(w)
})
const whole = (link: number, bytes: Uint8Array): Step => ({ kind: FRAME, body: [...u(4, link), ...bytes] })
/** The messages at `places` of a frame, as the tape of a thread that took them alone holds them (kind 25): under the frame's head, behind its count of messages. */
const part = (places: readonly number[], bytes: Uint8Array): Step => {
  const all = readFrame(bytes).messages.map((m) => bytes.subarray(m.body.byteOffset - bytes.byteOffset - MESSAGE_HEAD, m.body.byteOffset - bytes.byteOffset + m.body.length))
  return { kind: PART, body: [...u(4, LINK), places.length, ...places, all.length, ...bytes.subarray(0, HEAD), ...places.flatMap((k) => [...all[k] as Uint8Array])] }
}

test('an ask of a frame taken in part, beside another resource\'s asks on the same thread and link', () => {
  // Ask 7 of `stock` goes to thread 1, ask 8 of `orders` to thread 2.
  const cut = frame(ask(7, 'stock', 0), ask(8, 'orders', 1))
  const two = [...start(2), part([1], cut), ...ticks(40, 60)]
  const one = (...steps: Step[]): Step[] => [...start(1), ...steps, ...ticks(40, 60)]
  const said = /^a frame taken in part: the message at place 0 on link 5 of server 0 life 1 is on no thread's list; server 0 life 1( thread 1)?'s tape holds nothing of the link after it: a clean stop whose wait ran out can leave the thread's part unread$/
  const [before, after] = [whole(LINK, frame(ask(6, 'orders', 0))), whole(LINK, frame(ask(9, 'orders', 0)))]
  // `stock` is opened on the threads after the frame came, so the front took its ask.
  const late: Step[] = [tick(0), open(1, 0, 'orders'), before, after, ...ticks(10, 30), open(2, 0, 'stock'), ...ticks(40, 60)]
  rows([
    ['on its thread\'s list', life([FRONT, one(part([0], cut)), two]), null],
    ['past the end thread 1\'s tape lost', life([FRONT, one(before), two], { lost: [1] }), null],
    ['before an ask of the other resource on that tape', life([FRONT, one(before, after), two], { lost: [1] }), said],
    ['past the end the front\'s tape lost, the resource not open yet', life([FRONT, late, two], { lost: [0] }), null],
    ['the same, the front\'s tape whole', life([FRONT, late, two]), said],
    ['past the end the front\'s tape lost, an ask of the resource taken before', life([FRONT, one(whole(LINK, frame(ask(6, 'stock', 0)))), two], { lost: [0] }), said],
  ])
})

test('one frame a thread took in two parts, and a frame sent again', () => {
  // A `SUB` between them, whose number another thread holds, cuts a frame there: form 9 goes first.
  const cut = frame(ask(7, 'orders', 0), ask(8, 'orders', 1), ask(9, 'orders', 0))
  const of = (one: readonly (readonly number[])[], two: readonly (readonly number[])[]): Trace => life([FRONT, [...start(1), ...one.map((x) => part(x, cut)), ...ticks(40, 60)], [...start(2), ...two.map((x) => part(x, cut)), ...ticks(40, 60)]])
  const none = (place: number): RegExp => new RegExp(`^a frame taken in part: the message at place ${place} on link 5 of server 0 life 1 is on no thread's list`)
  assert.equal(of([[0], [2]], [[1]]).threads().parts, 1)
  assert.equal(of([[0], [2], [0], [2]], [[1], [1]]).threads().parts, 2)
  rows([
    ['in one part', of([[0, 2]], [[1]]), null],
    ['in two', of([[0], [2]], [[1]]), null],
    ['in two, and sent again so', of([[0], [2], [0], [2]], [[1], [1]]), null],
    ['in one, and sent again', of([[0, 2], [0, 2]], [[1], [1]]), null],
    ['its second part lost', of([[0]], [[1]]), none(2)],
    ['sent again, its second part lost', of([[0], [2], [0]], [[1], [1]]), none(2)],
    ['sent again, the other thread\'s lost', of([[0], [2], [0], [2]], [[1]]), none(1)],
  ])
})

test('a frame one thread took whole and another in part, by its PING', () => {
  // A `PING` goes to every thread: thread 1 takes every message, so its event is a whole frame's (kind 1).
  const both = frame((w) => putPing(w, { clock: 5, draining: false, retiring: false }), ask(7, 'orders', 0))
  const of = (one: readonly Step[], more: { lost?: readonly number[] } = {}): Trace => life([[...FRONT, part([0], both)], [...start(1), ...one, ...ticks(40, 60)], [...start(2), part([0], both), ...ticks(40, 60)]], more)
  const none = /^a frame taken in part: the message at place 1 on link 5 of server 0 life 1 is on no thread's list/
  assert.equal(of([whole(LINK, both)]).threads().parts, 1)
  rows([
    ['whole on its thread', of([whole(LINK, both)]), null],
    ['on no thread', of([]), none],
    ['the same frame whole on another link', of([whole(OTHER, both)]), none],
  ])
})

const hello = written((w) => {
  beginFrame(w)
  putHello(w, { project: 'shop', version: 1, lowest: 1, role: 'client', member: new Uint8Array(16), disk: new Uint8Array(16), nonce: new Uint8Array(16).fill(3), hashes: [], folds: [] })
  sealFrame(w)
})
/** A client's link comes up. */
const up = (link: number): Step => ({ kind: LINK_UP, body: [...u(4, link), ...(readFrame(hello).messages[0] as { body: Uint8Array }).body] })

test('a sub number used again for another resource of its thread: the other\'s picture holds no write of the first', () => {
  const sub = (name: string) => (w: Writer): void => putSub(w, { sub: 1, resource: id(name), selector: WHOLE, mode: STATE, group: 0, cursor: [], key: null })
  const key = keyOf(0), slot = slotOfStep(key)
  // The stock row stands at 5; the write of `orders` is at 1 on the same slot, and reached no one.
  const picture = (name: string): Trace => {
    const snap = frame((w) => putSnap(w, { sub: 1, first: true, last: true, place: [{ slot, at: { epoch: 0, seq: 5 } }], rows: [{ key: [key], version: { epoch: 0, seq: 5 }, value: 1 }] }))
    const tr = life([FRONT, [...start(1), up(LINK), up(OTHER), whole(LINK, frame(sub('orders'))), { ...whole(LINK, frame(sub(name))), frames: [{ link: LINK, bytes: snap }] }, whole(OTHER, frame(ask(1, 'orders', 0))), ...ticks(40, 60)], start(2)])
    const w = tr.writes()[0] as ReturnType<Trace['writes']>[number]
    tr.placed.set(w.id, [{ group: 'g', index: 1, slot, epoch: 0, seq: 1, seqs: [1], nothing: false, twice: null, rows: [], part: null, key: 'k', resource: Buffer.from(id('orders')).toString('hex') }])
    return tr
  }
  const seen = (tr: Trace): boolean[] => follow(tr, tr.writes()[0] as ReturnType<Trace['writes']>[number]).second.map((x) => x.picture)
  assert.deepEqual(seen(picture('orders')), [true])
  assert.deepEqual(seen(picture('stock')), [false])
})

test('an ask that makes several records is one write: a batch, a merge, a room write and a remove of nothing', () => {
  const key = keyOf(0), slot = slotOfStep(key)
  const numbers = (number: number) => ({ stream: 77n, number, floor: 1 })
  const set = (row: readonly string[], path: readonly string[] = []) => ({ type: 'update' as const, rows: [key, ...row], path: [...path], at: null, value: 1 })
  const item = (row: string): AskItem => ({ kind: 'write', write: { change: set([row]), guard: { kind: 'none' } } })
  const change = (number: number, row: readonly string[], path: readonly string[] = []): Body => ({ kind: 'change', numbers: numbers(number), change: set(row, path) })
  const nothing = (number: number, row: readonly string[] = ['a']): Body => ({ kind: 'outcome', numbers: numbers(number), rows: [key, ...row], outcome: { kind: 'nothing' } })
  // A life that takes one ask, seals `batches`, a batch each, from sequence 7, and answers `seq`.
  const taken1 = (asked: Partial<Ask>, batches: readonly (readonly Body[])[], seq: number): Trace => {
    const resource = id('orders')
    let at = 7
    const did = batches.map((bodies, i) => ({ resource, group: 0, index: 3 + i, bytes: written((w) => putBatch(w, { resource, group: 0, term: 2, base: at, time: 0 }, bodies.map((body) => ({ seq: at++, more: new Uint8Array(0), body, tail: new Uint8Array(0) })))) }))
    const all = (kind: number): Did[] => did.map((d) => ({ kind, ...d }))
    const answer = frame((w) => putAnswer(w, { ask: 1, stage: 0, code: 0, version: { epoch: 0, seq }, skipped: false, retryAfter: null, where: null, current: null, reason: null, result: null, check: null, home: null }))
    return life([FRONT, [
      ...start(1), up(LINK), { ...whole(LINK, frame(ask(1, 'orders', 0, asked))), did: all(SEALED) },
      { ...tick(40), did: all(APPENDED) }, { ...tick(50), did: [...all(COMMITTED), ...all(APPLIED)], frames: [{ link: LINK, bytes: answer }] }, ...ticks(60, 80),
    ], start(2)])
  }
  const batch: Partial<Ask> = { item: item('a'), more: [item('b'), item('c')] }
  const three = [change(1, ['a']), change(1, ['b']), change(1, ['c'])]
  const remove: Partial<Ask> = { item: { kind: 'write', write: { change: { type: 'remove', rows: [key, 'a'], path: [], at: null, value: undefined }, guard: { kind: 'none' } } } }
  const merge: Partial<Ask> = { item: { kind: 'write', write: { change: { ...set(['a']), value: { x: 1, y: 2 } }, guard: { kind: 'none' }, op: { kind: 'merge' } } } }
  const room = (value: unknown): Partial<Ask> => ({ item: { kind: 'write', write: { change: { ...set([]), value }, guard: { kind: 'none' }, room: true } } })
  const says = (what: string): RegExp => new RegExp(`^view made: .*: ${what}$`)
  for (const [name, tr, want] of [
    ['a batch of three', taken1(batch, [three], 9), null],
    ['a batch of three whose last removed nothing', taken1(batch, [[...three.slice(0, 2), nothing(1, ['c'])]], 5), null],
    ['a merge of two keys', taken1(merge, [[change(1, ['a'], ['x']), change(1, ['a'], ['y'])]], 8), null],
    ['a room write of two rows', taken1(room({ a: 1, b: 2 }), [[change(1, ['a']), change(1, ['b'])]], 8), null],
    ['a room write that changed nothing', taken1(room({}), [[nothing(1, [])]], 7), null],
    ['a remove of nothing', taken1(remove, [[nothing(1)]], 0), null],
    ['a batch\'s last record missing', taken1(batch, [three.slice(0, 2)], 8), says(`its record: 2 in one batch, the last at ${slot}:8, and its ask makes 3`)],
    ['a record more than its ask makes', taken1({}, [three.slice(0, 2)], 8), says(`its record: 2 in one batch, the last at ${slot}:8, and its ask makes 1`)],
    ['a batch cut in two entries', taken1(batch, [three.slice(0, 1), three.slice(1)], 9), says(`its record: 2 committed, at ${slot}:7, ${slot}:9`)],
    ['another write between its records', taken1({ item: item('a'), more: [item('b')] }, [[change(1, ['a']), change(2, ['z']), change(1, ['b'])]], 9), says(`its records: at ${slot}:7, ${slot}:9, not one after another`)],
    ['a merge judged twice', taken1(merge, [[...[1, 1].flatMap(() => [change(1, ['a'], ['x']), change(1, ['a'], ['y'])])]], 10), says(`its records: two of its 4 name "${key}"."a"."x"`)],
    ['a room write judged twice', taken1(room({ a: 1 }), [[change(1, ['a']), change(1, ['a'])]], 8), says(`its records: two of its 2 name "${key}"."a"`)],
    ['a batch of two writes on one row', taken1({ item: item('a'), more: [item('a')] }, [[change(1, ['a']), change(1, ['a'])]], 8), null],
    ['a batch answered by its first record', taken1(batch, [three], 7), says(`its answer: version 0.7, not its record's 0.9 \\(${slot}:9\\)`)],
    ['a remove of nothing answered by its record', taken1(remove, [[nothing(1)]], 7), says(`its answer: version 0.7, not its record's 0.7 \\(${slot}:7\\)`)],
    ['a room write that changed nothing answered by an older version', taken1(room({}), [[nothing(1, [])]], 6), says(`its answer: version 0.6, not its record's 0.7 \\(${slot}:7\\)`)],
  ] as const) {
    const { red, counts } = checkTrace(tr)
    if (want === null) assert.deepEqual([red, counts.done], [null, 1], name)
    else assert.match(red ?? 'green', want, name)
  }
})

test('a picture holds a write by its place, whether or not its row is still there, and its row is as the log has it', () => {
  const key = keyOf(0), slot = slotOfStep(key)
  // Another partition whose key falls on the same slot.
  let other = ''
  for (let i = 0; other === ''; i++) if (slotOfStep(`q${i}`) === slot) other = `q${i}`
  type Did1 = { readonly row: readonly string[], readonly path?: readonly string[], readonly value?: unknown, readonly and?: Did1 }
  // From sequence 7, one record a write: `k/a` made, changed at a field, removed, then `k/b` and
  // `<other>/a` made, and `k/a` changed at a field, which makes no row (the kernel's fold).
  const log: readonly Did1[] = [{ row: [key, 'a'], value: 1 }, { row: [key, 'a'], path: ['x'], value: 2 }, { row: [key, 'a'] }, { row: [key, 'b'], value: 3 }, { row: [other, 'a'], value: 4 }, { row: [key, 'a'], path: ['x'], value: 5 }]
  const resource = id('orders')
  const change = (x: Did1) => ({ type: x.value === undefined ? 'remove' as const : 'update' as const, rows: [...x.row], path: [...x.path ?? []], at: null, value: x.value })
  type Part = Omit<Partial<SnapOut>, 'at'> & { readonly again?: string, readonly delta?: number, readonly upTo?: number, readonly has?: readonly (readonly [string, string, number])[] }
  const rowsOf = (has: Part['has'] = []) => has.map(([p, row, seq]) => ({ key: [p, row], version: { epoch: 0, seq }, value: 1 }))
  // One client writes `did`, all the log unless told; another subscribes and is sent `parts`, a Tick
  // apart: a picture's part, or a `DELTA` of one record, its sub number used `again` for a partition
  // before it. `late` gives the applies last first, as a copy restored from a picture and then
  // another's tape, read after it, may.
  const seen = (parts: readonly Part[], { part = null, did = log, late = false }: { readonly part?: string | null, readonly did?: readonly Did1[], readonly late?: boolean } = {}): Trace => {
    let seq = 7
    const batches = did.map((x, i) => [x, ...(x.and === undefined ? [] : [x.and])].map((c): LogRecord => ({ seq: seq++, more: new Uint8Array(0), body: { kind: 'change', numbers: { stream: 77n, number: i + 1, floor: 1 }, change: change(c) }, tail: new Uint8Array(0) })))
    const all = (kind: number): Did[] => batches.map((rs, i) => ({ kind, resource, group: 0, index: 3 + i, bytes: written((w) => putBatch(w, { resource, group: 0, term: 2, base: (rs[0] as LogRecord).seq, time: 0 }, rs)) }))
    const item = (x: Did1): AskItem => ({ kind: 'write', write: { change: change(x), guard: { kind: 'none' } } })
    const asks = did.map((x, i) => ask(i + 1, 'orders', 0, { item: item(x), ...(x.and === undefined ? {} : { more: [item(x.and)] }) }))
    const answers = batches.map((rs, i) => (w: Writer): void => putAnswer(w, { ask: i + 1, stage: 0, code: 0, version: { epoch: 0, seq: (rs.at(-1) as LogRecord).seq }, skipped: false, retryAfter: null, where: null, current: null, reason: null, result: null, check: null, home: null }))
    const sub = (of: string | null): Step => whole(OTHER, frame((w) => putSub(w, { sub: 1, resource, selector: of === null ? WHOLE : PARTITION, mode: STATE, group: 0, cursor: [], key: of === null ? null : [of] })))
    const sent = ({ again: _a, delta, upTo, has, ...more }: Part) => frame((w) => {
      const place = (x: number) => [{ slot, at: { epoch: 0, seq: x } }]
      if (delta === undefined) putSnap(w, { sub: 1, first: true, last: upTo !== undefined, place: upTo === undefined ? null : place(upTo), rows: rowsOf(has), ...more })
      else putDelta(w, { sub: 1, touched: place(delta), runs: [{ timeStep: 0, index: 0, records: batches.flat().filter((x) => x.seq === delta) }] })
    })
    return life([FRONT, [
      ...start(1), up(LINK), up(OTHER), sub(part), { ...whole(LINK, frame(...asks)), did: all(SEALED) },
      { ...tick(40), did: all(APPENDED) }, { ...tick(50), did: [...all(COMMITTED), ...(late ? all(APPLIED).reverse() : all(APPLIED))], frames: [{ link: LINK, bytes: frame(...answers) }] },
      ...parts.flatMap((x, i) => [...(x.again === undefined ? [] : [sub(x.again)]), { ...tick(60 + 10 * i), frames: [{ link: OTHER, bytes: sent(x) }] }]),
      ...ticks(60 + 10 * parts.length, 90 + 10 * parts.length),
    ], start(2)])
  }
  /** The time of what holds each write, by the write's place in the log; null for none. */
  const times = (tr: Trace): (number | null)[] => {
    const by = new Map(tr.writes().map((w) => [Number(w.number), follow(tr, w).second]))
    return log.map((_, i) => by.get(i + 1)?.[0]?.hit?.t ?? null)
  }
  const [a, b, q] = [(seq: number) => [key, 'a', seq] as const, (seq: number) => [key, 'b', seq] as const, (seq: number) => [other, 'a', seq] as const]
  const cut = { cut: true, head: { key: [key, 'b'], version: { epoch: 0, seq: 10 }, whole: 9, piece: new Uint8Array(4) } }
  const rest = { first: false, piece: new Uint8Array(5) }
  for (const [name, tr, want, held] of [
    // `k/a` was removed at 9: the first picture holds its three writes, though no row of the slot is in it.
    ['a row removed before the picture', seen([{ upTo: 9 }, { upTo: 11, has: [b(10), q(11)] }]), null, [60, 60, 60, 70, 70, null]],
    ['the picture of a row as it was made', seen([{ upTo: 7, has: [a(7)] }]), null, [60, null, null, null, null, null]],
    ['and as a field of it was changed', seen([{ upTo: 8, has: [a(8)] }]), null, [60, 60, null, null, null, null]],
    ['a picture of two parts, held at its last', seen([{ has: [b(10)] }, { first: false, upTo: 11, has: [q(11)] }]), null, [70, 70, 70, 70, 70, null]],
    ['a row cut across them', seen([{ ...cut }, { ...rest, upTo: 11, has: [q(11)] }]), null, [70, 70, 70, 70, 70, null]],
    ['a picture whose last part never came', seen([{ has: [b(10)] }]), null, [null, null, null, null, null, null]],
    ['one begun again before its last part', seen([{ has: [a(7)] }, { upTo: 11, has: [b(10), q(11)] }]), null, [70, 70, 70, 70, 70, null]],
    ['a field\'s change of a row that is gone makes none', seen([{ upTo: 12, has: [b(10), q(11)] }]), null, [60, 60, 60, 60, 60, 60]],
    ['a partition\'s picture', seen([{ upTo: 11, has: [b(10)] }], { part: key }), null, [60, 60, 60, 60, null, null]],
    ['the other partition\'s of the slot', seen([{ upTo: 11, has: [q(11)] }], { part: other }), null, [null, null, null, null, 60, null]],
    ['a sub number used again, for that one', seen([{ upTo: 11, has: [b(10)] }, { again: other, upTo: 11, has: [q(11)] }], { part: key }), null, [60, 60, 60, 60, 70, null]],
    ['a last part with no first', seen([{ has: [a(7)] }, { first: false, upTo: 7 }, { first: false, upTo: 11, has: [b(10), q(11)] }]), null, [70, null, null, null, null, null]],
    ['a DELTA of a write, then a picture', seen([{ delta: 7 }, { upTo: 12, has: [b(10), q(11)] }]), null, [60, 70, 70, 70, 70, 70]],
    ['a picture, then a DELTA of a write in it', seen([{ upTo: 12, has: [b(10), q(11)] }, { delta: 7 }]), null, [60, 60, 60, 60, 60, 60]],
    ['the log read last first', seen([{ upTo: 8, has: [a(8)] }], { late: true }), null, [60, 60, null, null, null, null]],
    ['a picture that lost a row', seen([{ upTo: 11, has: [q(11)] }]), `holds no row "${key}"."b", and the log has it at 0.10`, null],
    ['a picture that lost a batch\'s second row', seen([{ upTo: 8, has: [[key, 'c', 7]] }], { did: [{ row: [key, 'c'], value: 1, and: { row: [key, 'd'], value: 2 } }] }), `holds no row "${key}"."d", and the log has it at 0.8`, null],
    ['one that kept a removed row', seen([{ upTo: 9, has: [a(8)] }]), `holds row "${key}"."a" at 0.8, and the log has it removed`, null],
    ['a row a field\'s change made of nothing', seen([{ upTo: 12, has: [a(12), b(10), q(11)] }]), `holds row "${key}"."a" at 0.12, and the log has it removed`, null],
    ['a row at an older version than its place', seen([{ upTo: 8, has: [a(7)] }]), `holds row "${key}"."a" at 0.7, and the log has it at 0.8`, null],
    ['a row of its first part lost with a second begun', seen([{ has: [b(10)] }, { upTo: 11, has: [q(11)] }]), `holds no row "${key}"."b", and the log has it at 0.10`, null],
  ] as const) {
    const { red, counts } = checkTrace(tr)
    if (want === null) assert.deepEqual([red, counts.done], [null, log.length], name)
    else assert.ok(red?.includes(`: its picture: one on server 0 life 1 thread 1 link ${OTHER}, sub 1, at ${slot}:`) === true && red.endsWith(want), `${name}: ${red ?? 'green'}`)
    if (held !== null) assert.deepEqual(times(tr), held, name)
  }
})
