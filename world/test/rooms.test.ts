// The rooms of `grouped` by hand (rooms.ts, judge.ts; spec/GROUPED.md 4): a room under the plain
// model of a judged write, then each of `alone`, `room-live` and `room-read` green on a log as it
// should be and red on each fault.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { type Judged, type JudgeCounts, type Want, judgedHold, took } from '../judge.ts'
import { Fold, type Rec } from '../log.ts'
import { MonitorRed } from '../monitor.ts'
import { HALL_METHODS, type Hands, Mirror, given, roomsHold } from '../rooms.ts'
import { Ack } from '../../client/src/handle.ts'
import { slotOfText } from '../../client/src/codec/slot.ts'
import { versionText } from '../../client/src/codec/version.ts'

const J = 'j0'
/** A record: its entry, its ask's number, or 0 for the slot leader's own stream, its row and its value, `undefined` for a remove. */
type Line = readonly [index: number, n: number, row: string, value: unknown]
const foldOf = (resource: string, ...lines: Line[]): Fold => new Fold([{
  resource, group: 0, times: [], indexes: [],
  records: lines.map(([index, n, row, value], at): Rec => ({
    group: 0, at, batch: 0, index, nth: 0, time: 10, slot: slotOfText(J), seq: at + 1, kind: 'change', stream: n === 0 ? 0n : 7n, number: n === 0 ? at + 1 : n,
    row: `${J}/${row}`, rows: [J, row], value, path: [], refusal: null, record: { more: new Uint8Array(), tail: new Uint8Array() } as unknown as Rec['record'],
  })),
}])
const red = (monitor: string, re: RegExp, run: () => void): void => {
  assert.throws(run, (e: unknown) => e instanceof MonitorRed && e.message.startsWith(`monitor: ${monitor}:`) && re.test(e.message), String(re))
}

const want = (row: string, x: unknown): Want => ({ row, path: [], verb: 'set', x })
const room = (x?: unknown): Want => ({ row: '', path: [], verb: 'room', ...(x === undefined ? {} : { x }) })
const ask = (n: number, wants: readonly Want[], seqs: readonly number[]): Judged =>
  ({ process: 3, part: J, wants, stream: 7n, number: BigInt(n), invoked: 1, floor: null, answered: 2, again: false, answer: { acks: seqs.map((seq) => new Ack([J], versionText(0, seq), false, null, null)) } })
const judged = (fold: Fold, ...asks: Judged[]): JudgeCounts => {
  const counts: JudgeCounts = {}
  judgedHold(fold, asks, counts)
  return counts
}

test('the model: a room write sets the rows given, then removes each held and not given', () => {
  const held = new Map(['a', 'b', 'c'].map((k, i) => [k, { value: k === 'c' ? undefined : i, seq: i, end: null, length: null }]))
  const of = (w: Want): unknown => { const got = took(held, w, 0); return 'no' in got ? got.no : got.made.map((m) => [m.row, m.value]) }
  assert.deepEqual(of(room({ d: 4, b: 5 })), [['d', 4], ['b', 5], ['a', undefined]])
  assert.deepEqual(of(room()), [['a', undefined], ['b', undefined]])
})

test('log-end: a room\'s writes, a batch over two rows and a room write, are the model\'s, and a row left standing is red', () => {
  const batch = ask(1, [want('a', 1), want('b', 2)], [1, 2]), set = ask(2, [room({ c: 3 })], [5])
  const lines: Line[] = [[1, 1, 'a', 1], [1, 1, 'b', 2], [2, 2, 'c', 3], [2, 2, 'b', undefined], [2, 2, 'a', undefined]]
  const counts = judged(foldOf('rooms', ...lines), batch, set)
  assert.deepEqual([counts['batches of several rows'], counts['rooms replaced'], counts['room taken']], [1, 1, 1], 'its removes in any order')
  red('log-end', /where the model makes/, () => judged(foldOf('rooms', ...lines.slice(0, 4)), batch, ask(2, [room({ c: 3 })], [4])))
})

const V = (v: number, saw: unknown = []): unknown => ({ v, saw })
type Call = Hands['calls'][number]
const call = (method: Call['method'], v: number, answer: Call['answer'], row = 'a'): Call => ({ process: 3, method, hall: J, row, v, stream: 3n, answered: 1, answer })
const none = foldOf('rooms')
const hold = (o: { rooms?: Fold, halls?: Fold, calls?: Call[], mirrors?: Mirror[], got?: Hands['got'][number][] }): JudgeCounts => {
  const counts: JudgeCounts = {}
  roomsHold(new Map([['rooms', o.rooms ?? none], ['halls', o.halls ?? foldOf('halls')]]), [{ calls: o.calls ?? [], mirrors: o.mirrors ?? [], got: o.got ?? [] }], [], counts)
  return counts
}

// fill(2), turn(3) on b, swap(5), empty(6).
const FILL = V(2), TURN = V(3, 2), SAW = [['a', 2], ['b', 3]], SWAP = V(5, SAW)
const STEPS: Line[] = [[1, 0, 'a', FILL], [1, 0, 'b', FILL], [2, 0, 'b', TURN], [3, 0, 'a', SWAP], [3, 0, 'b', undefined], [4, 0, 'a', undefined]]
const CALLS = [
  call('fill', 2, { saw: [], left: [['a', 2], ['b', 2]] }), call('turn', 3, { saw: 2, left: 3 }, 'b'),
  call('swap', 5, { saw: SAW, left: [['a', 5]] }), call('empty', 6, { saw: [['a', 5]], left: [] }),
]

test('alone: each step is what its method makes of the hall right before it, once, and was told so', () => {
  const halls = foldOf('halls', ...STEPS)
  const counts = hold({ halls, calls: CALLS })
  assert.deepEqual(Object.keys(HALL_METHODS).map((m) => counts[`${m} alone`]), [1, 1, 1, 1])
  hold({ halls, calls: CALLS.with(3, call('empty', 6, { code: 'timeout', outcome: 'unknown' })) })
  red('alone', /which no call there asked for/, () => hold({ halls, calls: CALLS.slice(0, 3) }))
  red('alone', /where alone on .* it leaves/, () => hold({ halls: foldOf('halls', ...STEPS.with(2, [2, 0, 'b', V(3, 9)])), calls: CALLS }))
  red('alone', /told .*, where alone it reads/, () => hold({ halls, calls: CALLS.with(1, call('turn', 3, { saw: null, left: 3 }, 'b')) }))
  red('alone', /was told refused, conflict/, () => hold({ halls, calls: CALLS.with(1, call('turn', 3, { code: 'conflict', outcome: 'refused' }, 'b')) }))
  red('alone', /lands again/, () => hold({ halls: foldOf('halls', ...STEPS.slice(0, 2), [2, 0, 'a', FILL]), calls: CALLS }))
  red('alone', /told done, and the log does not hold it/, () => hold({ halls: foldOf('halls', ...STEPS.slice(0, 2)), calls: CALLS }))
})

interface Entry { readonly type: string, readonly partition: string, readonly key: string, readonly row?: unknown, readonly prev?: unknown, readonly version?: string }
const add = (key: string, row: unknown, seq: number): Entry => ({ type: 'add', partition: J, key, row, version: versionText(0, seq) })
const gone = (key: string, prev: unknown): Entry => ({ type: 'remove', partition: J, key, prev })
/** A link on the room, handed each of `calls`: the rows it gives, and its entries. */
const linked = (...calls: (readonly [rows: object | undefined, ...diff: Entry[]])[]): Mirror => {
  const m = new Mirror('client 3', 'rooms', J, null)
  calls.forEach(([rows, ...diff], k) => assert.equal(m.take(given(rows, 1), { first: k === 0, diff }), null))
  return m
}
const ROOM: Line[] = [[1, 1, 'a', 1], [1, 1, 'b', 2], [2, 2, 'c', 3], [2, 2, 'a', undefined], [2, 2, 'b', undefined]]

test('room-live: a call\'s diff fits what it showed and makes what it gives', () => {
  const take = (rows: object | undefined, first: boolean, ...diff: Entry[]): string | null => linked([{ a: 1 }, add('a', 1, 1)]).take(given(rows, 1), { first, diff })
  assert.equal(take({ a: 1, b: 2 }, false, add('b', 2, 2)), null)
  assert.equal(take(undefined, false, gone('a', 1)), null)
  assert.match(take({ a: 1 }, false, add('b', 2, 2)) as string, /its diffs make \{a: 1, b: 2\}, and it was given \{a: 1\}/)
  assert.match(take({ a: 2 }, false, add('a', 2, 2)) as string, /an entry .* where it showed 1/)
  assert.match(take({ a: 1 }, true) as string, /call 2 says first true/)
})

test('room-live: each room shown is one the log had after a whole write, never an older one, and the last is the log\'s end', () => {
  const rooms = foldOf('rooms', ...ROOM)
  const begun = [{ a: 1, b: 2 }, add('a', 1, 1), add('b', 2, 2)] as const
  const last = [{ c: 3 }, add('c', 3, 3), gone('a', 1), gone('b', 2)] as const
  assert.deepEqual([hold({ rooms, mirrors: [linked(begun, last)] })['rooms shown'], hold({ rooms, mirrors: [linked([{ c: 3 }, add('c', 3, 3)])] })['links still open']], [2, 1])
  red('room-live', /which no whole write left there/, () => hold({ rooms, mirrors: [linked([{ a: 1 }, add('a', 1, 1)], [{ a: 1, b: 2 }, add('b', 2, 2)], last)] }))
  red('room-live', /which no whole write left there/, () => hold({ rooms, mirrors: [linked(begun, [{ a: 1, b: 2, c: 3 }, add('c', 3, 3)], [{ c: 3 }, gone('a', 1), gone('b', 2)])] }))
  red('room-live', /where the log has it at 1/, () => hold({ rooms, mirrors: [linked([{ a: 1, b: 2 }, add('a', 1, 2), add('b', 2, 2)], last)] }))
  red('room-live', /where the log leaves \{j0: \{c: 3\}\}/, () => hold({ rooms, mirrors: [linked(begun)] }))
  const back = linked(begun, last)
  assert.equal(back.take(given({ a: 1, b: 2 }, 1), { first: false, diff: [gone('c', 3), add('a', 1, 1), add('b', 2, 2)] }), null)
  back.open = false
  red('room-live', /since what it showed before/, () => hold({ rooms, mirrors: [back] }))
})

test('room-read: a read gives what a whole write left, at or past the last version told done', () => {
  const rooms = foldOf('rooms', ...ROOM)
  const got = (row: string | null, value: object | number | undefined, floor: number, version?: number): Hands['got'][number] =>
    ({ process: 3, resource: 'rooms', room: J, row, floor, value: row === null ? given(value, 1) : value, version: version === undefined ? undefined : versionText(0, version) })
  hold({ rooms, got: [got(null, undefined, 0), got(null, { a: 1, b: 2 }, 2, 2), got(null, { c: 3 }, 5, 3), got('a', 1, 0, 1), got('a', undefined, 5), got('c', 3, 5, 3)] })
  red('room-read', /its log never left that/, () => hold({ rooms, got: [got(null, { a: 1 }, 0, 1)] }))
  red('room-read', /its log never left that/, () => hold({ rooms, got: [got(null, { b: 2, c: 3 }, 0, 3)] }))
  red('room-read', /told done at sequence 5/, () => hold({ rooms, got: [got(null, { a: 1, b: 2 }, 5, 2)] }))
  red('room-read', /told done at sequence 5/, () => hold({ rooms, got: [got('a', 1, 5, 1)] }))
})
