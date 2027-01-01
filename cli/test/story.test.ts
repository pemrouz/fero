// What `fero debug` prints (cli/DESIGN.md 2.7), over answers written by hand: no run, no recording.
import test from 'node:test'
import assert from 'node:assert/strict'
import type { Kept, Ran } from '../../debug/calls.ts'
import type { Change, Did, Op } from '../../debug/tries.ts'
import type { Entry, Happened } from '../../debug/words.ts'
import { entries, keptText, ranText, rowText, story } from '../story.ts'

const T = new Date().setHours(14, 31, 40, 0)
const change = (c: Partial<Change>): Change => ({ row: ['o-1'], type: 'update', path: [], value: undefined, op: null, version: '1', ...c })
const entry = (i: number, e: Partial<Entry>): Entry => ({
  at: `orders/0/${i}.0`, time: T + i * 1000, table: 'orders', row: ['o-1'], by: 'client', within: null, call: null, op: null, if: null,
  changes: [], end: 'done', code: null, reason: null, returned: undefined, version: null, ...e,
})
const op = (name: Op['name'], value?: unknown, bounds: Partial<Op> = {}): Op => ({ name, value, min: null, max: null, ...bounds })
const sell = (arg: number): Entry['call'] => ({ method: 'sell', arg })
const SOLD = entry(1, { call: sell(1), changes: [change({ path: ['qty'], value: 1 })], returned: { left: 1 } })
const TOO_MANY = entry(2, { call: sell(5), end: 'refused', code: 'threw', reason: 'only 1 left' })

/** Numbers as a session gives them: in the order entries are first named. */
const numbers = (...first: string[]): (at: string) => string => {
  const ats = [...first]
  return (at) => `#${ats.includes(at) ? ats.indexOf(at) + 1 : ats.push(at)}`
}
const server = (a: string | null): string => `server ${a}`
/** The lines of `some`, with one space for the room between two columns. */
const lines = (some: readonly Entry[], under: readonly string[] = ['o-1']): string[] => entries({ entries: some, recorded: T }, numbers(), under).map((l) => l.replace(/ {2,}/g, '  '))

test('each entry is a line: what was asked, by whom when it was not a client, and how it ended', () => {
  const gone = { end: 'gone', version: null } as const
  assert.deepEqual(lines([
    entry(0, { changes: [change({ value: { item: 'tea', qty: 2 } })] }), SOLD, TOO_MANY,
    entry(3, { changes: [change({ path: ['qty'], value: 7, version: null })], if: { version: '1' }, ...gone }),
    entry(4, { by: 'method', within: 'orders/-/call', changes: [change({ type: 'insert', path: ['tags'], value: 'x' })] }),
    entry(5, { op: op('incr', 2), changes: [change({ path: ['qty'], value: 3 })] }),
    entry(6, { op: op('incr', -2, { min: 0 }), changes: [change({ path: ['qty'], op: op('incr', -2, { min: 0 }), version: null })], end: 'refused', code: 'conflict' }),
    entry(7, { call: sell(1), end: 'refused', code: 'rule-timeout', reason: 'a long word of fero itself' }),
    entry(8, { by: 'deriver', changes: [change({ type: 'remove', path: ['note'] })] }),
    entry(9, { by: null, call: { method: null, arg: undefined }, end: null }),
    entry(10, { call: sell(1), end: 'gone' }),
    entry(11, { by: 'fero', reason: 'ttl', changes: [change({ type: 'remove' })] }),
  ]), [
    ' #1  14:31:40  set { "item": "tea", "qty": 2 }  done',
    ' #2  14:31:41  sell(1)  done',
    ' #3  14:31:42  sell(5)  refused: only 1 left',
    ' #4  14:31:43  set qty 7  not kept (if { "version": "1" })',
    ' #5  14:31:44  add to tags "x", by #13  done',
    ' #6  14:31:45  set qty incr(2), now 3  done',
    ' #7  14:31:46  set qty incr(-2, { "min": 0 })  refused: conflict',
    ' #8  14:31:47  sell(1)  refused: rule-timeout',
    ' #9  14:31:48  remove note, by a deriver  done',
    '#10  14:31:49  a call  under way',
    '#11  14:31:50  sell(1)  how it ended is not known',
    '#12  14:31:51  remove, by fero: its ttl ran out  done',
  ], 'what a line names and is not listed itself is numbered after the lines')
})

test('an entry is listed with what its row has beyond what was asked about, and its first changes', () => {
  const batch = entry(2, { row: [], changes: ['a', 'b', 'c', 'd', 'e'].map((k) => change({ row: [k], value: 1 })) })
  assert.deepEqual(lines([SOLD, batch], []), [' #1  14:31:41  o-1  sell(1)  done', ' #2  14:31:42  set a 1, set b 1, set c 1, 2 more  done'])
  assert.deepEqual(lines([batch], ['d']), [' #1  14:31:42  set 1, set a 1, set b 1, 2 more  done'], 'the row that was asked about comes first')
  const said = entry(1, { row: ['general', 'm1'], changes: [change({ row: ['general', 'm1'], value: { text: 'hi' } })] })
  assert.deepEqual(lines([said], ['general']), [' #1  14:31:41  m1  set { "text": "hi" }  done'])
})

test('an op is as an app gives it, each change of a batch its own, and is what it came to where the log has that', () => {
  const asks = (...changes: Partial<Change>[]): Entry => entry(1, { changes: changes.map((c) => change({ version: null, ...c })), end: 'refused', code: 'conflict' })
  const got = (e: Entry): string => lines([e])[0]?.replace(/^.*?:41  /, '') ?? ''
  assert.equal(got(asks({ path: ['qty'], op: op('incr', -2, { min: 0, max: 9 }) }, { path: ['tags'], op: op('push', ['a', 'b']) }, { path: ['at'], op: op('now', 0) })),
    'set qty incr(-2, { "min": 0, "max": 9 }), set tags push("a", "b"), set at now()  refused: conflict')
  const merge = op('merge', { item: 'tea', qty: 3 })
  assert.equal(got({ ...asks({ op: merge }), op: merge }), 'set merge({ "item": "tea", "qty": 3 })  refused: conflict')
  assert.equal(got(entry(1, { op: merge, changes: [change({ path: ['item'], value: 'tea' }), change({ path: ['qty'], value: 3 })] })), 'set item "tea", set qty 3  done')
  assert.equal(got(entry(1, { op: op('push', ['a']), changes: [change({ type: 'insert', path: ['tags'], value: 'a' })] })), 'add to tags "a"  done')
})

test('a long value is cut, and not how the entry ended', () => {
  const long = entry(1, { changes: [change({ value: 'x'.repeat(500) })] }), list = { entries: [long, TOO_MANY], recorded: T }
  assert.deepEqual(entries(list, numbers(), ['o-1'], 60), [` #1  14:31:41  set "${'x'.repeat(17)}…  done`, ` #2  14:31:42  sell(5)${' '.repeat(16)}  refused: only 1 left`])
  assert.ok(entries(list, numbers(), ['o-1'], 0).every((l) => l.length <= 120), 'where the width is not known too')
})

test('what the recording does not hold is said', () => {
  const [first] = entries({ entries: [SOLD], recorded: TOO_MANY.time }, numbers(), ['o-1'])
  assert.equal(first, 'The recording goes back to 14:31:42. Before it, who asked is not known, and what was refused is not listed.')
  const [none] = entries({ entries: [SOLD], recorded: null }, numbers(), ['o-1'])
  assert.equal(none, 'There is no recording here: who asked is not known, and what was refused is not listed.')
  assert.deepEqual(entries({ entries: [], recorded: null }, numbers(), ['o-1']), [])
})

test('a call step by step: what it read, what ran it again, and what it answered', () => {
  const time = SOLD.time, none = { code: null, reason: null, returned: undefined }
  const read = (value: number): { row: string[], path: string[], value: number, version: null } => ({ row: ['o-1'], path: ['qty'], value, version: null })
  const steps: Happened[] = [
    { what: 'asked', from: 'client', copy: 0, server: '1', time },
    { what: 'try', n: 1, server: '1', time: null, reads: [read(3)], changes: [], end: 'clash', code: null, reason: null, moved: [TOO_MANY.at] },
    { what: 'try', n: 2, server: '1', time: null, reads: [read(2)], changes: SOLD.changes, end: 'stands', code: null, reason: null, moved: [] },
    { what: 'ended', server: '1', time: time + 3, ...none, returned: { left: 1 } },
    { what: 'logged', term: 1, server: '1', time: time + 1 },
  ]
  const told = [
    '#1  sell(1) on orders o-1 at 14:31:41, done',
    '  0 ms  a client asks',
    '        try 1 is run again',
    '          read o-1 qty  3',
    '          #2 changed what it had read',
    '        try 2 stands',
    '          read o-1 qty  2',
    '          set qty 1',
    '  3 ms  it ends: done, returned { "left": 1 }',
    '        in the log: it stands',
  ]
  assert.deepEqual(story({ entry: SOLD, steps, lacks: null }, numbers(SOLD.at, TOO_MANY.at), server), told)
  const short = story({ entry: SOLD, steps: steps.filter((s) => s.what !== 'try'), lacks: 'start' }, numbers(), server)
  assert.equal(short.at(-1), 'What it read and wrote on the way is not shown: the recording from when it began has gone.')
})

test('steps of more than one server name it, a time is by one clock alone, and a refusal says why in full', () => {
  const e = entry(2, { call: sell(5), end: 'refused', code: 'rule-timeout', reason: 'it waits' }), why = { code: 'rule-timeout', reason: 'it waits' }
  const steps: Happened[] = [
    { what: 'asked', from: 'client', copy: 1, server: '2', time: e.time },
    { what: 'passed on', from: '2', copy: 0, server: '1', time: e.time - 1 },
    { what: 'try', n: 1, server: '1', time: null, reads: [{ row: ['o-9'], path: [], value: undefined, version: null }], changes: [], end: 'refused', ...why, moved: [] },
    { what: 'logged', term: 1, server: '1', time: e.time + 2 },
    { what: 'copied', server: '2', time: null },
    { what: 'told', server: '2', time: e.time + 2, ...why },
  ]
  assert.deepEqual(story({ entry: e, steps, lacks: null }, numbers(), server), [
    '#1  sell(5) on orders o-1 at 14:31:42, refused: rule-timeout (it waits)',
    '  0 ms  server 2  a client asks, again',
    '        server 1  passed on by server 2',
    '        server 1  try 1 is refused: rule-timeout (it waits)',
    '                    read o-9  nothing there',
    '        server 1  in the log: that it was called',
    '        server 2  on its disk too',
    '  2 ms  server 2  told it is refused: rule-timeout (it waits)',
  ])
})

test('a call on the whole table step by step: each thing it asked, and how that went', () => {
  const e = entry(3, { row: [], call: { method: 'move', arg: ['o-1', 'o-2'] }, returned: 1 }), none = { code: null, reason: null, returned: undefined }
  const made = { what: 'made', server: '1', time: null, changes: [], end: 'done', ...none } as const
  const steps: Happened[] = [
    { what: 'asked', from: 'server', copy: 0, server: '1', time: e.time },
    { ...made, row: ['o-1'], call: sell(1), returned: { left: 1 } },
    { ...made, row: ['o-2'], call: null, changes: [change({ row: ['o-2'], value: { qty: 1 } })] },
    { ...made, row: [], call: null, changes: [change({ row: ['a'], value: 1 }), change({ row: ['b'], type: 'remove' })], end: null },
  ]
  assert.deepEqual(story({ entry: e, steps, lacks: null }, numbers(), server), [
    '#1  move(["o-1", "o-2"]) on orders at 14:31:43, done',
    '  0 ms  the server\'s own code asks',
    '        asks o-1 sell(1): done, returned { "left": 1 }',
    '        asks set o-2 { "qty": 1 }: done',
    '        asks 2 changes: no answer came',
    '          set a 1',
    '          remove b',
  ])
})

test('a story names who made it, each row of a room, and every change of a batch', () => {
  const none = { code: null, reason: null, returned: undefined }, logged = { what: 'logged', term: 1, server: '1', time: T } as const
  const rooms = ['m1', 'm2', 'm3', 'm4'].map((m) => change({ row: ['general', m], value: 1 })), room = entry(0, { row: ['general'], call: { method: 'fill', arg: undefined }, by: 'method', within: 'x', changes: rooms })
  const steps: Happened[] = [{ what: 'try', n: 1, server: '1', time: null, reads: [], changes: rooms.slice(0, 2), end: 'stands', ...none, moved: [] }, logged]
  assert.deepEqual(story({ entry: room, steps, lacks: null }, numbers('x'), server), [
    '#2  fill() on orders general at 14:31:40, by #1, done', '        try 1 stands', '          set m1 1', '          set m2 1', '  0 ms  in the log: it stands'])
  const batch = { ...room, call: null, by: 'client' } as const
  assert.deepEqual(story({ entry: batch, steps: [logged], lacks: null }, numbers(), server), [
    '#1  set m1 1, set m2 1, set m3 1, 1 more on orders general at 14:31:40, done', '  set m1 1', '  set m2 1', '  set m3 1', '  set m4 1', '  0 ms  in the log: it stands'])
})

test('a row right after an entry, with the entry each field is from', () => {
  const row = { at: SOLD.at, table: 'orders', row: ['o-1'], value: { item: 'tea', qty: 1 }, version: '2', before: undefined, fields: { qty: SOLD.at, item: 'orders/0/0.0' } }
  const n = numbers('orders/0/0.0', SOLD.at)
  assert.deepEqual(rowText(row, n), ['orders o-1 right after #2', '{ "item": "tea", "qty": 1 }', 'item by #1, qty by #2', 'before it: no row'])
  assert.deepEqual(rowText({ ...row, value: undefined, before: 3, fields: {} }, n), ['orders o-1 right after #2', 'no row', 'before it: 3'])
})

test('a call run again says what it did then and does now, and nothing twice', () => {
  const did = (d: Partial<Did>): Did => ({ changes: [], made: [], code: null, reason: null, returned: undefined, end: d.code === undefined ? 'done' : 'refused', ...d })
  const ran = (r: Partial<Ran>): Ran => ({ same: true, differs: null, then: did({}), now: null, repeats: true, lacks: [], reached: [], threw: null, printed: '', ...r })
  const again = (e: Entry, r: Partial<Ran>): string[] => ranText(e, ran(r), 'server.ts', numbers()), SAFE = 'No row was changed, and nothing outside was reached.'
  const no = did({ code: 'threw', reason: 'only 1 left' }), sold = did({ changes: [change({ path: ['qty'], value: -4 })], returned: { left: -4 } })
  assert.deepEqual(again(TOO_MANY, { then: no }), ['#1  sell(5) on orders o-1, again with server.ts: the same', SAFE])
  assert.deepEqual(again(TOO_MANY, { same: false, differs: 'question 1: its end', then: no, now: sold }), [
    '#1  sell(5) on orders o-1, again with server.ts: not the same',
    '  then  refused: only 1 left',
    '  now   set qty -4',
    '        done, returned { "left": -4 }',
    SAFE,
  ])
  assert.deepEqual(again(TOO_MANY, { same: false, differs: 'question 1: its write 1', then: no, now: no }).slice(1), [
    '  then  refused: only 1 left', '  now   refused: only 1 left', 'The two read the same here. What differs first is question 1: its write 1.', SAFE,
  ])

  // What its code did beside its call.
  assert.deepEqual(again(SOLD, { printed: 'qty is 2\n  so 1 is left\n' }).slice(1), ['It printed:', '  qty is 2', '    so 1 is left', SAFE])
  assert.deepEqual(again(SOLD, { lacks: [['o-9', 'qty']], repeats: false, reached: ['connects to api.example.com:443'] }).slice(1), [
    'It now reads o-9 qty, which it did not then. What was there is not known here, so it was told there is nothing.',
    'Two runs of it differ: it goes by something of its own, such as the clock, a random number or a count, and not by what ctx gives.',
    'No row was changed. It was stopped where it', '  connects to api.example.com:443',
  ])

  // A call that ended its server came to no end then, and comes to one once it is mended.
  const fatal = entry(3, { row: [], call: { method: 'pack', arg: undefined }, end: 'gone' }), asks = { ...did({}), row: ['o-1'], call: sell(1), end: 'done' as const }
  const threw = 'Error: boom\n    at server.ts:3:9', none = did({ end: null }), head = '#1  pack() on orders, again with server.ts:'
  assert.deepEqual(again(fatal, { then: none, now: did({ made: [asks], end: null }), threw }), [
    `${head} the same as far as it came`, 'It threw where nothing caught it, which ends its server:', '  Error: boom', '      at server.ts:3:9', SAFE,
  ])
  const sells = ['  now   asks o-1 sell(1): done', '        done, returned 1', SAFE]
  assert.deepEqual(again(fatal, { then: none, now: did({ made: [asks], returned: 1 }) }), [`${head} it comes to its end`, '  then  its server ended first', ...sells])
  // So did one that is still under way; and code that waits for what never comes has no end now.
  const waits = { ...fatal, end: null }
  assert.deepEqual(again(waits, { then: none, now: did({ made: [asks], returned: 1 }) }).slice(1), ['  then  it has not ended yet', ...sells])
  assert.deepEqual(again(waits, { then: none, now: none }), [`${head} the same as far as it came`, '  then  it has not ended yet', '  now   it does not end', SAFE])
  assert.deepEqual(again(SOLD, { same: false, then: did({ returned: 1 }), now: none }).slice(1, 3), ['  then  done, returned 1', '  now   it does not end'])
  // New code that throws so comes to no end now.
  assert.deepEqual(again(SOLD, { same: false, then: did({ returned: 1 }), now: did({ made: [asks], end: null }), threw }).slice(1, 4), ['  then  done, returned 1', '  now   asks o-1 sell(1): done', 'It threw where nothing caught it, which ends its server:'])
})

test('a call kept in a file says every value in it, and what hiding one did', () => {
  const kept = (k: Partial<Kept>, hidden: string[] = []): string[] =>
    keptText('sell-o-1.case', { text: 'x'.repeat(412), values: { row: ['o-1'], qty: [2, 1] }, same: true, differs: null, reached: [], threw: null, ...k }, 'server.ts', hidden)
  const HEAD = ['sell-o-1.case, 412 bytes: this one call, with these values in it:', '  row  "o-1"', '  qty  2, 1'], LAST = 'Run it anywhere: fero debug sell-o-1.case --with server.ts'
  assert.deepEqual(kept({}), [...HEAD, LAST])
  assert.match(kept({ text: 'é'.repeat(620) })[0] ?? '', /^sell-o-1\.case, 1\.2 KB:/)
  const line = (k: Partial<Kept>, hidden?: string[]): string[] => kept(k, hidden).slice(3, -1)
  assert.deepEqual(line({}, ['qty']), ['With qty hidden it still does the same.'])
  assert.deepEqual(line({ same: false, differs: 'question 1: its end' }, ['qty', 'row']), ['With qty and row hidden it does something else, so the value matters to what it did.'])
  assert.deepEqual(line({ same: false, differs: 'question 1: its end' }), ['Run from the file it does something else, and first differs in question 1: its end.'])
  assert.deepEqual(line({ same: null }, ['qty']), ['server.ts is not the code it ran with: the file keeps what it did then.'])
})
