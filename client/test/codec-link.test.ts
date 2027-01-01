// HELLO and PING (SHAPES 7.3), the whole ASK and ANSWER (7.5), beyond the golden files: each
// kind round trips, each refusal by name, in wire's order, and what a refusal leaves.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { Reader, Writer, type Why } from '../src/codec/num.ts'
import { endMessage, readMessage } from '../src/codec/frame.ts'
import { type Hello, type Ping, putHello, readHello, readPing } from '../src/codec/link.ts'
import { type Ask, type AskBody, type AskHead, type AskNumbers, beginAsk, encodeAskCall, encodeAskItem, putAsk, putAskBody, readAsk } from '../src/codec/ask.ts'
import { isNamed } from '../src/codec/code.ts'
import { type Answer, type CheckAnswer, type Group, GROUPED, STREAM, hasCurrent, hasHome, hasRetry, hasWhere, readAnswer } from '../src/codec/answer.ts'
import { again, hex, bytes, putRefuses, refuses, write } from './bytes.ts'
import { putAnswer, putPing } from './server-half.ts'

/** A message's body, read by `read` after its head: for bytes made by hand. */
const body = (h: string): Uint8Array => bytes(h)

const id = (b: number): Uint8Array => new Uint8Array(16).fill(b)
const ZERO = new Uint8Array(16)

test('HELLO and PING round trip, and refuse what has no form', () => {
  const hellos: Hello[] = [
    { project: 'shop', version: 1, lowest: 1, role: 'client', member: ZERO, disk: new Uint8Array(16), nonce: id(5), hashes: [], folds: [] },
    { project: 'café', version: 2, lowest: 1, role: 'member', member: id(9), disk: new Uint8Array(16), nonce: id(5), hashes: [], folds: [] },
    { project: 'shop', version: 1, lowest: 1, role: 'member', member: id(9), disk: id(13), nonce: id(5), hashes: [id(0xa1), id(0xb2)],
      folds: [{ schedule: 4n, fold: 1n }, { schedule: 4n, fold: 2n ** 64n - 1n }, { schedule: 5n, fold: 0n }] },
    { project: '', version: 1, lowest: 1, role: 'directory', member: ZERO, disk: ZERO, nonce: id(5), hashes: [], folds: [] },
    { project: 'shop', version: 1, lowest: 1, role: 'directory', member: id(9), disk: id(13), nonce: id(5), hashes: [id(0xa1)], folds: [] },
  ]
  for (const h of hellos) assert.deepEqual(again(putHello, (_, b) => readHello(b), h), h)
  for (const p of [{ clock: 0, draining: false, retiring: false }, { clock: 2 ** 53 - 1, draining: true, retiring: true }] as Ping[]) {
    assert.deepEqual(again(putPing, readPing, p), p)
  }
  const h = hellos[0] as Hello
  const m = hellos[2] as Hello
  putRefuses(putHello, { ...h, member: id(1) }, 'NotZero')
  putRefuses(putHello, { ...h, disk: id(1) }, 'NotZero')
  putRefuses(putHello, { ...h, hashes: [id(1)] }, 'BadCount')
  putRefuses(putHello, { ...h, folds: [{ schedule: 4n, fold: 1n }] }, 'BadCount')
  putRefuses(putHello, { ...hellos[3] as Hello, disk: id(1) }, 'NotZero')
  putRefuses(putHello, { ...hellos[4] as Hello, folds: [{ schedule: 4n, fold: 1n }] }, 'BadCount')
  putRefuses(putHello, { ...m, folds: [{ schedule: 4n, fold: 1n }, { schedule: 4n, fold: 1n }] }, 'BadList')
  putRefuses(putHello, { ...m, folds: [{ schedule: 2n ** 64n, fold: 1n }] }, 'Unencodable')
  putRefuses(putHello, { ...m, hashes: [new Uint8Array(15)] }, 'Unencodable')
  putRefuses(putHello, { ...h, role: 'peer' as Hello['role'] }, 'Unencodable')
  putRefuses(putHello, { ...h, version: 256 }, 'Unencodable')
  putRefuses(putHello, { ...h, nonce: new Uint8Array(15) }, 'Unencodable')
  putRefuses(putHello, { ...h, project: 'a' + String.fromCharCode(0xd800) }, 'NotUtf8')
  putRefuses(putPing, { clock: 2 ** 53, draining: false, retiring: false }, 'UnsafeNumber')
  putRefuses(putPing, { clock: -1, draining: false, retiring: false }, 'Unencodable')
  putRefuses(putPing, { clock: 1, draining: 1 as unknown as boolean, retiring: false }, 'Unencodable')
  // The read: a role, then a client's ids, its counts; a clock past 2^53 only after the trailing bytes.
  const hello = (role: string, member: string, disk = '00'.repeat(16), counts = '0000'): Uint8Array =>
    body('0473686f70' + '0101' + role + member + disk + '05'.repeat(16) + counts)
  refuses(() => readHello(hello('04', '00'.repeat(16))), 'BadCode')
  refuses(() => readHello(hello('02', '01' + '00'.repeat(15))), 'NotZero')
  refuses(() => readHello(hello('02', '00'.repeat(16), '01' + '00'.repeat(15))), 'NotZero')
  refuses(() => readHello(hello('02', '00'.repeat(16), '00'.repeat(16), '01' + 'a1'.repeat(16) + '00')), 'BadCount')
  refuses(() => readHello(hello('03', '00'.repeat(16), '00'.repeat(16), '000104' + '01')), 'BadCount')
  refuses(() => readHello(hello('01', '01'.repeat(16), '00'.repeat(16), '00020401' + '0401')), 'BadList')
  refuses(() => readHello(hello('01', '01'.repeat(16), '00'.repeat(16), '02' + 'a1'.repeat(16))), 'PastEnd')
  assert.equal(readHello(hello('01', '01' + '00'.repeat(15))).role, 'member')
  assert.equal(readHello(hello('03', '01' + '00'.repeat(15))).role, 'directory')
  refuses(() => readHello(Uint8Array.of(...hello('02', '00'.repeat(16)), 0)), 'Trailing')
  // Two faults: a client's member id that is not zero, then a nonce cut short. wire checks the
  // ids before it reads the nonce, so NotZero; a role that is not 1 to 3 before a cut member id.
  refuses(() => readHello(hello('02', '01' + '00'.repeat(15)).subarray(0, 48)), 'NotZero')
  refuses(() => readHello(hello('04', '01' + '00'.repeat(15)).subarray(0, 12)), 'BadCode')
  putRefuses(putHello, { ...h, member: id(1), nonce: new Uint8Array(15) }, 'NotZero')
  refuses(() => readPing(0, body('0000000000002000')), 'UnsafeNumber')
  refuses(() => readPing(0, body('0000000000002000' + '00')), 'Trailing')
  refuses(() => readPing(4, body('0100000000000000')), 'BadFlags')
  // The ids are copies, never views of the frame.
  const b = hello('02', '00'.repeat(16))
  const got = readHello(b)
  b.fill(0)
  assert.equal(got.nonce[0], 5)
})

const plain = (stream: bigint, number: number, floor: number, before: number): AskNumbers => ({ stream, number, floor, before })
const DERIVER = (1n << 63n) | 7n
const marks = (number: bigint, floor: bigint, before: bigint): AskNumbers => ({ mark: true, stream: DERIVER, number, floor, before })
const R = id(7)

const ask = (over: Partial<Ask>): Ask => ({
  ask: 3, kind: 'write', resource: R, check: null, numbers: plain(9n, 4, 2, 3), copy: 0, callId: over.kind === 'hint' ? 0 : 7, timeLeft: 5000, stage: 0,
  rows: [], path: [], call: null,
  item: { kind: 'write', write: { change: { type: 'update', rows: ['u1'], path: ['name'], at: null, value: 'ab' }, guard: { kind: 'version', version: { epoch: 1, seq: 300 } }, marked: false } },
  ...over,
})

test('ASK: each kind round trips, a deriver\'s numbers as bigints past 2^53', () => {
  const check = { name: 'orders', version: 1, incarnation: 0 }
  const asks: Ask[] = [
    ask({}),
    ask({ check, copy: 2 ** 53 - 1, callId: 2 ** 53 - 1, timeLeft: 0 }),
    ask({ numbers: marks(2n ** 64n - 1n, 2n ** 53n + 1n, 0n), item: { kind: 'write', write: { change: { type: 'insert', rows: ['l'], path: [], at: 2, value: 7 }, guard: { kind: 'absent' }, marked: true } } }),
    ask({ numbers: marks(77055n, 76801n, 76801n), item: { kind: 'mark', slot: 4095 } }),
    ask({ kind: 'call', rows: ['u1'], path: ['cart', 0], item: null, call: { method: 'add', arg: { n: [1, undefined] } } }),
    ask({ kind: 'call', numbers: plain(9n, 0, 0, 0), item: null, call: { method: 'ping', arg: undefined } }),
    ask({ kind: 'hint', resource: ZERO, check, numbers: plain(9n, 0, 0, 0), item: null }),
    ask({ kind: 'hint', resource: R, check, numbers: plain(9n, 0, 0, 0), item: null }),
    ask({ kind: 'hint', resource: ZERO, check: { name: '', version: 255, incarnation: 2 ** 53 - 1 }, numbers: marks(0n, 0n, 0n), item: null }),
  ]
  for (const a of asks) assert.deepEqual(again(putAsk, readAsk, a), a)
  // `mark: false` writes as no mark.
  assert.equal(hex(write((w) => putAsk(w, ask({ numbers: { mark: false, stream: 9n, number: 4, floor: 2, before: 3 } })))), hex(write((w) => putAsk(w, ask({})))))
})

test('ASK: the writer refuses in the read\'s order, and leaves the writer as it was', () => {
  const check = { name: 'orders', version: 1, incarnation: 0 }
  const hint = ask({ kind: 'hint', resource: ZERO, check, numbers: plain(9n, 0, 0, 0), item: null })
  const call = ask({ kind: 'call', rows: ['u1'], item: null, call: { method: 'add', arg: 1 } })
  const cases: [Ask, Why, string][] = [
    [ask({ kind: 'alter' as Ask['kind'] }), 'Unencodable', 'a kind with no code'],
    [ask({ ask: 2 ** 53 }), 'UnsafeNumber', 'an ask number past 2^53'],
    [ask({ ask: -1 }), 'Unencodable', 'a negative ask number'],
    [ask({ resource: new Uint8Array(4) }), 'Unencodable', 'a short resource id'],
    [ask({ stage: 3 }), 'BadCode', 'stage 3'],
    [ask({ stage: 1 }), 'NotZero', 'stage 1, named but not built'],
    [ask({ stage: 2 }), 'NotZero', 'stage 2, named but not built'],
    [ask({ numbers: { mark: true, stream: 9n, number: 1n, floor: 1n, before: 0n } }), 'BadMark', 'marks on a plain stream'],
    [ask({ numbers: plain(DERIVER, 1, 1, 0) }), 'BadMark', 'plain numbers on a deriver\'s stream'],
    [ask({ numbers: plain(1n << 64n, 1, 1, 0) }), 'Unencodable', 'a stream past 64 bits'],
    [ask({ numbers: plain(9n, 2 ** 53, 1, 0) }), 'UnsafeNumber', 'a number past 2^53'],
    [ask({ numbers: marks(1n << 64n, 1n, 0n) }), 'Unencodable', 'a mark past 64 bits'],
    [ask({ item: null }), 'BadCount', 'a write with no item'],
    [ask({ path: ['x'] }), 'NotZero', 'a write\'s path'],
    [ask({ item: { kind: 'mark', slot: 9 } }), 'BadMark', 'a bare mark on a plain stream'],
    [ask({ numbers: marks(1n, 1n, 0n) }), 'BadMark', 'a plain write on a deriver\'s stream'],
    [ask({ call: { method: 'x', arg: 1 } }), 'Unencodable', 'a call on a write'],
    [{ ...call, item: hint.item ?? ask({}).item }, 'BadCount', 'an item on a call'],
    [{ ...call, rows: [], path: ['cart'] }, 'EmptyKey', 'a field path with no row'],
    [{ ...call, rows: [] }, 'NotZero', 'a root call\'s numbers'],
    [{ ...call, call: null }, 'Unencodable', 'a call with no method'],
    [{ ...call, call: { method: 'x', arg: 'a\ud800' } }, 'NotUtf8', 'a lone surrogate argument'],
    [{ ...hint, check: null }, 'BadFlags', 'a hint without its check'],
    [{ ...hint, item: ask({}).item }, 'BadCount', 'an item on a hint'],
    [{ ...hint, numbers: plain(9n, 1, 0, 0) }, 'NotZero', 'a hint\'s number'],
    [{ ...hint, callId: 1 }, 'NotZero', 'a hint\'s call id'],
    [ask({ callId: 0 }), 'BadCount', 'a write\'s call id of 0'],
    [{ ...call, callId: 0 }, 'BadCount', 'a call\'s call id of 0'],
    [ask({ callId: 0, path: ['x'] }), 'BadCount', 'a write\'s call id of 0 before its path'],
    [ask({ callId: 2 ** 53 }), 'UnsafeNumber', 'a call id past 2^53'],
    [{ ...hint, callId: 2 ** 53 }, 'NotZero', 'a hint\'s call id past 2^53: wire\'s name first'],
    // A call id of 0 is named with the count, before every later check of a call or a hint.
    [{ ...call, rows: [], callId: 0 }, 'BadCount', 'a root call\'s call id of 0 before its numbers'],
    [{ ...call, rows: [], path: ['cart'], callId: 0 }, 'BadCount', 'a call\'s call id of 0 before a field path with no row'],
    [{ ...call, callId: 0, call: { method: 'x', arg: 'a\ud800' } }, 'NotUtf8', 'a call\'s argument, encoded first, before its call id of 0'],
    [{ ...hint, check: null, callId: 1 }, 'BadFlags', 'a hint without its check, before its call id'],
    [{ ...hint, item: ask({}).item, callId: 1 }, 'BadCount', 'an item on a hint, before its call id'],
    [{ ...hint, call: { method: 'x', arg: 1 } }, 'Unencodable', 'a call on a hint'],
    // The read's order: BadCount before BadMark, and wire's names before UnsafeNumber.
    [ask({ ask: 2 ** 53, item: null }), 'BadCount', 'no item, with an ask number past 2^53'],
    [{ ...hint, check: null, item: ask({}).item }, 'BadFlags', 'no check, with an item'],
    [ask({ copy: 2 ** 53, item: null }), 'BadCount', 'no item, with a copy number past 2^53'],
    [ask({ timeLeft: 2 ** 53, path: ['x'] }), 'NotZero', 'a write\'s path, with a time left past 2^53'],
    [ask({ check: { ...check, incarnation: 2 ** 53 }, numbers: marks(1n, 1n, 0n) }), 'BadMark', 'a plain write on a deriver\'s stream, with an incarnation past 2^53'],
    [{ ...call, numbers: plain(9n, 2 ** 53, 0, 0), call: { method: 'x', arg: 'a\ud800' } }, 'NotUtf8', 'a lone surrogate argument, with a number past 2^53'],
    [ask({ copy: 2 ** 53 }), 'UnsafeNumber', 'a copy number past 2^53'],
    [ask({ timeLeft: 2 ** 53 }), 'UnsafeNumber', 'a time left past 2^53'],
    // The read takes the item before it checks the item's bit 6 against the stream.
    [ask({ item: { kind: 'write', write: { change: { type: 'update', rows: ['u1'], path: [], at: null, value: 'a\ud800' }, guard: { kind: 'none' }, marked: true } } }), 'NotUtf8', 'the item\'s own fault before BadMark'],
    [ask({ item: { kind: 'mark', slot: 4096 } }), 'BadSlot', 'a bare mark\'s slot before BadMark'],
    [ask({ check: { ...check, incarnation: 2 ** 53 } }), 'UnsafeNumber', 'an incarnation past 2^53'],
  ]
  for (const [a, why, what] of cases) putRefuses(putAsk, a, why, what)
})

test('ASK: an item or a call encoded once goes after a fresh head on each copy, as a resend puts it (write-surface.2)', () => {
  // A head and a body encoded once, written as wire's begin_ask, put_item and end_message do.
  const copy = (h: AskHead, body: AskBody | null): Uint8Array => write((w) => {
    const at = beginAsk(w, h, body)
    if (body !== null) putAskBody(w, body)
    endMessage(w, at)
  })
  const headOf = (a: Ask): AskHead => { const { item: _i, call: _c, ...h } = a; return h }
  const check = { name: 'orders', version: 1, incarnation: 0 }
  const write1 = ask({})
  const marked = ask({ numbers: marks(2n ** 64n - 1n, 2n ** 53n + 1n, 0n), item: { kind: 'write', write: { change: { type: 'insert', rows: ['l'], path: [], at: 2, value: 7 }, guard: { kind: 'absent' }, marked: true } } })
  const bare = ask({ numbers: marks(77055n, 76801n, 76801n), item: { kind: 'mark', slot: 4095 } })
  const call = ask({ kind: 'call', rows: ['u1'], path: ['cart', 0], item: null, call: { method: 'add', arg: { n: [1, undefined] } } })
  const hint = ask({ kind: 'hint', resource: ZERO, check, numbers: plain(9n, 0, 0, 0), item: null })
  for (const a of [write1, marked, bare, call, hint]) {
    const body = a.item !== null ? encodeAskItem(a.item) : a.call !== null ? encodeAskCall(a.call) : null
    const bodies: string[] = []
    // The first send, then a resend: a new ask number, copy number, time left and floor, the
    // check on the first only; the body's bytes are the ones kept, never encoded again.
    const first: Ask = { ...a, check: a.kind === 'hint' ? check : null }
    const again1: Ask = { ...a, ask: 41, copy: 1, timeLeft: 4200, check: a.kind === 'hint' ? check : { ...check, incarnation: 2 } }
    for (const b of [first, again1]) {
      const bytes1 = copy(headOf(b), body)
      assert.equal(hex(bytes1), hex(write((w) => putAsk(w, b))), `${a.kind}: not putAsk's bytes`)
      const r = new Reader(bytes1)
      const m = readMessage(r)
      const got = readAsk(m.flags, m.body)
      assert.deepEqual(got, b)
      assert.equal(got.copy, b.copy)
      if (body !== null) bodies.push(hex(m.body.subarray(m.body.length - body.bytes.length)))
    }
    if (body !== null) assert.deepEqual(bodies, [hex(body.bytes), hex(body.bytes)])
  }
  // The head refuses as putAsk does, the item's bit 6 against its stream among them, and leaves
  // the writer as it was.
  const item = encodeAskItem(write1.item as NonNullable<Ask['item']>)
  const markedItem = encodeAskItem(marked.item as NonNullable<Ask['item']>)
  const callBody = encodeAskCall({ method: 'add', arg: 1 })
  const headRefuses = (h: AskHead, body: AskBody | null, why: Why, what: string): void => {
    const w = new Writer()
    w.raw(bytes('aabb'))
    refuses(() => beginAsk(w, h, body), why, what)
    assert.equal(hex(w.bytes()), 'aabb', `${what}: a refused head left bytes`)
  }
  const h = headOf(write1)
  for (const [hh, body, why, what] of [
    [h, markedItem, 'BadMark', 'a marked item on a plain stream'],
    [headOf(marked), item, 'BadMark', 'a plain item on a deriver\'s stream'],
    [h, null, 'BadCount', 'a write with no item'],
    [h, callBody, 'BadCount', 'a write with a call'],
    [headOf(call), item, 'BadCount', 'an item on a call'],
    [headOf(call), null, 'Unencodable', 'a call with no method'],
    [headOf(hint), item, 'BadCount', 'an item on a hint'],
    [headOf(hint), callBody, 'Unencodable', 'a call on a hint'],
    [{ ...headOf(hint), check: null }, item, 'BadFlags', 'a hint without its check, with an item'],
    [{ ...h, stage: 3 }, item, 'BadCode', 'stage 3'],
    [{ ...h, path: ['x'] }, item, 'NotZero', 'a write\'s path'],
    [{ ...h, callId: 0, path: ['x'] }, item, 'BadCount', 'a write\'s call id of 0, before its path'],
    [{ ...headOf(call), rows: [], callId: 0 }, callBody, 'BadCount', 'a root call\'s call id of 0, before its numbers'],
    [{ ...headOf(hint), check: null, callId: 1 }, null, 'BadFlags', 'a hint without its check, before its call id'],
    [{ ...h, copy: 2 ** 53 }, item, 'UnsafeNumber', 'a copy number past 2^53'],
    [{ ...h, timeLeft: 2 ** 53 }, markedItem, 'BadMark', 'wire\'s name before UnsafeNumber'],
    [h, { kind: 'item', bytes: item.bytes } as unknown as AskBody, 'Unencodable', 'an item with no bit 6 said'],
    [h, { kind: 'item', marked: false, bytes: [1] } as unknown as AskBody, 'Unencodable', 'a body that is not bytes'],
    // A body made or changed by hand: the head checks the bit 6 its bytes carry, never a second
    // copy of it, so it cannot write an ask the read refuses BadMark.
    [h, { kind: 'item', marked: false, bytes: Uint8Array.of(0x48, 0, 0) }, 'Unencodable', 'a bare mark said unmarked'],
    [headOf(marked), { ...item, marked: true }, 'Unencodable', 'a plain item said marked'],
    [h, { kind: 'item', marked: false, bytes: new Uint8Array(0) }, 'Unencodable', 'an item of no bytes'],
    [h, { kind: 'item', marked: true, bytes: Uint8Array.of(0x48, 0, 0) }, 'BadMark', 'a bare mark on a plain stream'],
  ] as [AskHead, AskBody | null, Why, string][]) headRefuses(hh, body, why, what)
  assert.ok(Object.isFrozen(item) && Object.isFrozen(callBody), 'an encoded body can be changed')
  // The body is checked once, where it is encoded.
  refuses(() => encodeAskItem({ kind: 'write', write: { change: { type: 'update', rows: ['u1'], path: [], at: null, value: 'a\ud800' }, guard: { kind: 'none' } } }), 'NotUtf8')
  refuses(() => encodeAskItem({ kind: 'mark', slot: 4096 }), 'BadSlot')
  refuses(() => encodeAskCall({ method: 'a\ud800', arg: 1 }), 'NotUtf8')
  refuses(() => encodeAskCall({ method: 'add', arg: 2n }), 'Unencodable')
  refuses(() => encodeAskCall(null as unknown as { method: string, arg: unknown }), 'Unencodable')
})

test('ASK: the read refuses by wire\'s names, in wire\'s order', () => {
  // A hint: ask 3, kind 5, a zero resource, the check, stream 9, 0, 0, copy 0, call id 0, 5000 ms, 0, stage 0, no path, count 0.
  const hint = (kind = '05', resource = '00'.repeat(16), numbers = '000000', count = '00', tail = '', callId = '00'): Uint8Array =>
    body('03' + kind + resource + '066f726465727301' + '00' + '0900000000000000' + numbers.slice(0, 4) + '00' + callId + '8827' + numbers.slice(4) + '00' + '0000' + count + tail)
  assert.equal(readAsk(1, hint()).kind, 'hint')
  refuses(() => readAsk(0, hint()), 'BadFlags')
  refuses(() => readAsk(2, hint()), 'BadFlags')
  refuses(() => readAsk(1, hint('03')), 'BadCode')
  refuses(() => readAsk(1, hint('04')), 'BadCode')
  assert.deepEqual([...readAsk(1, hint('05', '07'.repeat(16))).resource], Array(16).fill(7))
  refuses(() => readAsk(1, hint('05', '00'.repeat(16), '010000')), 'NotZero')
  refuses(() => readAsk(1, hint('05', '00'.repeat(16), '000000', '01')), 'BadCount')
  refuses(() => readAsk(1, hint('05', '00'.repeat(16), '000000', '00', '00')), 'Trailing')
  // A hint's call id other than 0 (field 19), as wire names it: NotZero, after its count.
  refuses(() => readAsk(1, hint('05', '00'.repeat(16), '000000', '00', '', '01')), 'NotZero')
  refuses(() => readAsk(1, hint('05', '00'.repeat(16), '000000', '01', '', '01')), 'BadCount')
  // A hint without its check, as the walk gave the flags: its fields shift, so it is read
  // without one and refused BadFlags when every field read.
  const noCheck = body('03' + '05' + '00'.repeat(16) + '0900000000000000' + '0000' + '00' + '00' + '8827' + '00' + '00' + '0000' + '00')
  refuses(() => readAsk(0, noCheck), 'BadFlags')
  // A hint with no check and a count of 1: wire names the missing check first.
  refuses(() => readAsk(0, body('03' + '05' + '00'.repeat(16) + '0900000000000000' + '0000' + '00' + '00' + '8827' + '00' + '00' + '0000' + '01')), 'BadFlags')
  // A write: ask 3, stream 9, number 4, floor 2, copy 0, call id 7, 5000 ms, before 3, stage 0,
  // then its path, its count and its item. A count of 0, or a call id of 0, is named before a
  // path, as wire has it; a count of 2 is a batch's (spec/SURFACE.md 5.8 pick 1), so with a path
  // it is the path that is named, and with one write the count past it.
  const item = hex(encodeAskItem({ kind: 'write', write: { change: { type: 'update', rows: ['u1'], path: [], at: null, value: 1 }, guard: { kind: 'none' } } }).bytes)
  const writeAsk = (path: string, count: string, callId = '07'): Uint8Array =>
    body('03' + '01' + '07'.repeat(16) + '0900000000000000' + '0402' + '00' + callId + '8827' + '03' + '00' + path + count + item)
  assert.equal(readAsk(0, writeAsk('0000', '01')).kind, 'write')
  refuses(() => readAsk(0, writeAsk('0101027531' + '00', '02')), 'NotZero')
  refuses(() => readAsk(0, writeAsk('0101027531' + '00', '00')), 'BadCount')
  refuses(() => readAsk(0, writeAsk('0000' + '', '02')), 'BadCount')
  refuses(() => readAsk(0, writeAsk('0101027531' + '00', '01')), 'NotZero')
  refuses(() => readAsk(0, writeAsk('0000', '01', '00')), 'BadCount')
  refuses(() => readAsk(0, writeAsk('0101027531' + '00', '01', '00')), 'BadCount')
  // A plain stream's number past 2^53: wire reads it; the client refuses it, but only after
  // the trailing bytes.
  // A call: row "u1", no field path, count 0, method "add", argument 3.
  const wide = (number: bigint, tail: string): Uint8Array => write((w) => {
    w.raw(bytes('03' + '02' + '07'.repeat(16) + '0900000000000000'))
    w.varintBig(number)
    w.raw(bytes('02' + '00' + '07' + '8827' + '03' + '00' + '0101027531' + '00' + '00' + '03616464' + '0506' + tail))
  })
  assert.deepEqual(readAsk(0, wide(2n ** 53n - 1n, '')).call, { method: 'add', arg: 3 })
  refuses(() => readAsk(0, wide(2n ** 53n, '')), 'UnsafeNumber')
  refuses(() => readAsk(0, wide(2n ** 53n, '00')), 'Trailing')
  refuses(() => readAsk(0, wide(2n ** 64n - 1n, '')), 'UnsafeNumber')
  // On a deriver's stream the same number is a mark, and reads whole.
  const marked = wide(2n ** 64n - 1n, '')
  marked.set(bytes('0700000000000080'), 18)
  assert.equal(readAsk(0, marked).numbers.number, 2n ** 64n - 1n)
  // Each other field kept as a JavaScript number: 2^53 is refused UnsafeNumber, and only once
  // every check of wire's has passed, so a byte after the call is named Trailing first.
  const W53 = '8080808080808010'
  interface CallBytes { ask?: string, incarnation?: string, numbers?: string, copy?: string, callId?: string, time?: string, rows?: string, path?: string, method?: string }
  const call = (f: CallBytes, tail = ''): [number, Uint8Array] => [
    f.incarnation === undefined ? 0 : 1,
    body((f.ask ?? '03') + '02' + '07'.repeat(16) + (f.incarnation === undefined ? '' : '066f726465727301' + f.incarnation) + '0900000000000000' + (f.numbers ?? '0000')
      + (f.copy ?? '00') + (f.callId ?? '07') + (f.time ?? '8827') + '00' + '00' + (f.rows ?? '0101027531') + (f.path ?? '00') + '00' + (f.method ?? '03616464') + '0506' + tail),
  ]
  // A call id of 0 is BadCount, read with the count, before a root call's numbers, a field path
  // with no row and the method, as wire reads it; each with a call id of 7 meets its own name.
  for (const [f, why] of [
    [{ rows: '00', numbers: '0400' }, 'NotZero'],
    [{ rows: '00', path: '0101027531' }, 'EmptyKey'],
    [{ method: '02c328' }, 'NotUtf8'],
  ] as [CallBytes, Why][]) {
    refuses(() => readAsk(...call(f)), why, JSON.stringify(f))
    refuses(() => readAsk(...call({ ...f, callId: '00' })), 'BadCount', `${JSON.stringify(f)} with a call id of 0`)
  }
  for (const f of [{ ask: W53 }, { incarnation: W53 }, { copy: W53 }, { callId: W53 }, { time: W53 }]) {
    const [flags, good] = call(Object.fromEntries(Object.keys(f).map((k) => [k, '01'])))
    assert.equal(readAsk(flags, good).call?.method, 'add')
    refuses(() => readAsk(...call(f)), 'UnsafeNumber', JSON.stringify(f))
    refuses(() => readAsk(...call(f, '00')), 'Trailing', JSON.stringify(f))
  }
})

test('ANSWER: each code\'s fields round trip, and only with their code', () => {
  const base: Answer = { ask: 3, stage: 0, code: 0, version: null, skipped: false, retryAfter: null, where: null, current: null, reason: null, result: null, check: null, home: null }
  const layout = [{ first: 0, len: 2048, group: 0 }, { first: 2048, len: 2048, group: 1 }]
  const check: CheckAnswer = {
    resource: R, version: 1, incarnation: 2 ** 53 - 1, layout,
    groups: [
      { number: 0, incarnation: 0, leader: 1, members: [{ peer: 1n, id: id(1), address: '10.0.0.1:7000' }, { peer: 2n ** 64n - 1n, id: id(2), address: 'b' }] },
      { number: 1, incarnation: 3, leader: 255, members: [] },
    ],
    shape: GROUPED,
  }
  const folder: CheckAnswer = { ...check, groups: [{ number: 0, incarnation: 0, leader: 1, members: [{ peer: 1n, id: id(1), address: 'a' }, { peer: 1n, id: id(1), address: 'b' }] }, check.groups[1] as Group] }
  const answers: Answer[] = [
    base,
    { ...base, check: folder },
    { ...base, version: { epoch: 0, seq: 77 } },
    { ...base, skipped: true },
    { ...base, result: { value: undefined } },
    { ...base, result: { value: { total: 12 } } },
    { ...base, code: 141, retryAfter: 0, where: '10.0.0.2:7000' },
    { ...base, code: 140, retryAfter: 250 },
    { ...base, code: 75, retryAfter: 100 },
    { ...base, code: 51, current: { epoch: 2, seq: 1 } },
    { ...base, code: 56, reason: 'threw' },
    // A reason rides with any refusal, or with none.
    { ...base, code: 56 },
    { ...base, code: 4, reason: 'row' },
    { ...base, code: 50, current: { epoch: 0, seq: 80 }, reason: '8 tries' },
    { ...base, code: 144 },
    { ...base, code: 1 },
    { ...base, code: 26 },
    { ...base, code: 146 },
    { ...base, check },
    { ...base, code: 50, current: { epoch: 0, seq: 80 }, check },
    { ...base, version: { epoch: 0, seq: 77 }, check },
    { ...base, code: 124, home: 2 },
    { ...base, code: 124, home: 0 },
    { ...base, code: 124, home: 2 ** 53 - 1 },
    // An op's done answer: its version and the number it made.
    { ...base, version: { epoch: 0, seq: 77 }, result: { value: 4 } },
  ]
  for (const a of answers) assert.deepEqual(again(putAnswer, readAnswer, a), a)
  const cases: [Answer, Why, string][] = [
    [{ ...base, code: 50, current: { epoch: 0, seq: 1 }, skipped: true }, 'BadFlags', 'skipped with a refusal'],
    [{ ...base, code: 50, current: { epoch: 0, seq: 1 }, version: { epoch: 0, seq: 1 } }, 'BadFlags', 'a version with a refusal'],
    [{ ...base, code: 56, reason: 'x', result: { value: 1 } }, 'Unencodable', 'a result with a refusal'],
    [{ ...base, skipped: true, version: { epoch: 0, seq: 1 } }, 'BadFlags', 'skipped with a version'],
    [{ ...base, skipped: true, result: { value: 1 }, version: { epoch: 0, seq: 1 } }, 'BadFlags', 'skipped with a result and a version'],
    [{ ...base, code: 124, check }, 'BadFlags', 'a check\'s answer with wrong-cluster'],
    [{ ...base, code: 124 }, 'Unencodable', 'wrong-cluster with no home incarnation'],
    [{ ...base, home: 2 }, 'Unencodable', 'a home incarnation with done'],
    [{ ...base, code: 124, home: 2 ** 53 }, 'UnsafeNumber', 'a home incarnation past 2^53'],
    [{ ...base, stage: 3 }, 'BadCode', 'stage 3'],
    [{ ...base, stage: 1 }, 'NotZero', 'stage 1, named but not built'],
    [{ ...base, stage: 2 }, 'NotZero', 'stage 2, named but not built'],
    [{ ...base, code: 27 }, 'BadCode', 'code 27, which 11.7 does not name'],
    [{ ...base, code: 255 }, 'BadCode', 'code 255'],
    [{ ...base, code: 148, skipped: true }, 'BadCode', 'an unnamed code before the flags'],
    [{ ...base, code: 256 }, 'Unencodable', 'code 256'],
    [{ ...base, retryAfter: 5 }, 'Unencodable', 'a retry after with done'],
    [{ ...base, code: 140 }, 'Unencodable', 'no-leader with no retry after'],
    [{ ...base, code: 141, retryAfter: 0 }, 'Unencodable', 'moved with no where'],
    [{ ...base, code: 50 }, 'Unencodable', 'conflict with no current'],
    [{ ...base, reason: 'x' }, 'BadFlags', 'a reason with done'],
    [{ ...base, where: 'x' }, 'Unencodable', 'a where with done'],
    [{ ...base, code: 140, retryAfter: 2 ** 53 }, 'UnsafeNumber', 'a retry after past 2^53'],
    [{ ...base, skipped: 1 as unknown as boolean }, 'Unencodable', 'skipped that is not true or false'],
    [{ ...base, result: { value: 'a\ud800' } }, 'NotUtf8', 'a lone surrogate result'],
    [{ ...base, check: { ...check, layout: [{ first: 0, len: 0, group: 0 }] } }, 'BadLayout', 'a run of no slot'],
    [{ ...base, check: { ...check, layout: [{ first: 0, len: 2049, group: 0 }, { first: 2048, len: 2048, group: 1 }] } }, 'BadLayout', 'runs that overlap'],
    [{ ...base, check: { ...check, layout: [{ first: 2048, len: 1, group: 0 }, { first: 0, len: 1, group: 1 }] } }, 'BadLayout', 'runs that fall'],
    [{ ...base, check: { ...check, layout: [{ first: 0, len: 4097, group: 0 }] } }, 'BadLayout', 'a run past slot 4,095'],
    [{ ...base, check: { ...check, layout: [{ first: 0, len: 2048, group: 0 }, { first: 2048, len: 2 ** 53, group: 1 }] } }, 'BadLayout', 'a run past 2^53'],
    [{ ...base, check: { ...check, layout: [] } }, 'BadLayout', 'no run'],
    [{ ...base, check: { ...check, layout: [{ first: 0, len: 2048, group: 0 }] } }, 'BadLayout', 'a layout short of slot 4,096'],
    [{ ...base, check: { ...check, layout: [{ first: 1, len: 4095, group: 0 }] } }, 'BadLayout', 'a layout that starts past slot 0'],
    [{ ...base, check: { ...check, layout: [{ first: 0, len: 2000, group: 0 }, { first: 2001, len: 2095, group: 1 }] } }, 'BadLayout', 'a gap'],
    [{ ...base, check: { ...check, layout: [{ first: 0, len: 2048, group: 0 }, { first: 2048, len: 2048, group: 0 }] } }, 'BadLayout', 'two touching runs of one group'],
    [{ ...base, check: { ...check, layout: [{ first: 0, len: 4096, group: 2 }] } }, 'BadLayout', 'a run whose group is not listed'],
    [{ ...base, check: { ...check, groups: [check.groups[1] as Group, check.groups[0] as Group] } }, 'BadLayout', 'groups that fall'],
    [{ ...base, check: { ...check, groups: [check.groups[0] as Group, check.groups[0] as Group, check.groups[1] as Group] } }, 'BadLayout', 'a group twice'],
    [{ ...base, check: { ...check, groups: [{ ...(check.groups[0] as Group), members: [...(check.groups[0] as Group).members].reverse() }, check.groups[1] as Group] } }, 'BadLayout', 'members that fall'],
    [{ ...base, check: { ...check, groups: [{ ...(check.groups[0] as Group), leader: 0, members: [{ peer: 4n, id: id(1), address: 'b' }, { peer: 4n, id: id(1), address: 'b' }] }, check.groups[1] as Group] } }, 'BadLayout', 'one server twice'],
    [{ ...base, check: { ...check, groups: [{ ...(check.groups[0] as Group), leader: 0, members: [{ peer: 4n, id: id(1), address: 'b' }, { peer: 4n, id: id(1), address: 'a' }] }, check.groups[1] as Group] } }, 'BadLayout', 'the servers of one folder falling'],
    [{ ...base, check: { ...check, groups: [{ number: 0, incarnation: 0, leader: 1, members: [] }] } }, 'BadCode', 'a leader hint past the members'],
    [{ ...base, check: { ...check, incarnation: 2 ** 53 } }, 'UnsafeNumber', 'an incarnation past 2^53'],
    [{ ...base, check: { ...check, groups: [{ number: 0, incarnation: 0, leader: 255, members: [{ peer: -1n, id: id(1), address: 'a' }] }] } }, 'Unencodable', 'a negative peer id'],
    // wire's names before UnsafeNumber, and a group's own fault before a run's unlisted group.
    [{ ...base, code: 140, retryAfter: 2 ** 53, check: { ...check, groups: [{ number: 0, incarnation: 0, leader: 3, members: [] }] } }, 'BadCode', 'a bad leader hint, with a retry after past 2^53'],
    [{ ...base, ask: 2 ** 53, code: 27 }, 'BadCode', 'an unnamed code, with an ask number past 2^53'],
    [{ ...base, ask: 2 ** 53, check: { ...check, layout: [] } }, 'BadLayout', 'no run, with an ask number past 2^53'],
    [{ ...base, check: { ...check, incarnation: 2 ** 53, layout: [] } }, 'BadLayout', 'no run, with an incarnation past 2^53'],
    [{ ...base, check: { ...check, groups: [{ ...(check.groups[0] as Group), incarnation: 2 ** 53 }, { number: 1, incarnation: 0, leader: 0, members: [] }] } }, 'BadCode', 'a later group\'s bad leader hint, with a group\'s incarnation past 2^53'],
    [{ ...base, check: { ...check, groups: [{ ...(check.groups[0] as Group), incarnation: 2 ** 53 }, check.groups[1] as Group] } }, 'UnsafeNumber', 'a group\'s incarnation past 2^53'],
    // Two faults in one group: its leader past its members, and its number falling: BadCode.
    [{ ...base, check: { ...check, groups: [check.groups[1] as Group, { number: 0, incarnation: 0, leader: 0, members: [] }] } }, 'BadCode', 'a bad leader hint in a group whose number falls'],
    // An unlisted run's group is found only once every group is put: group 1 is a run's and
    // is not listed, group 2 is put, and group 3's own fault is named.
    [{ ...base, check: { ...check, groups: [check.groups[0] as Group, { number: 2, incarnation: 0, leader: 255, members: [] }, { number: 3, incarnation: 0, leader: 0, members: [] }] } }, 'BadCode', 'a later group\'s bad leader hint, with a run\'s group not listed'],
    [{ ...base, check: { ...check, groups: [check.groups[0] as Group, { number: 2, incarnation: 0, leader: 255, members: [] }, { number: 3, incarnation: 0, leader: 255, members: [{ peer: 1n, id: id(1), address: '\ud800' }] }] } }, 'NotUtf8', 'a later group\'s address, with a run\'s group not listed'],
    [{ ...base, check: { ...check, groups: [check.groups[0] as Group, { number: 2, incarnation: 0, leader: 255, members: [] }] } }, 'BadLayout', 'a run\'s group not listed'],
    // Bounds: a run of no slot between two legal runs; a leader hint equal to the count of members.
    [{ ...base, check: { ...check, layout: [{ first: 0, len: 2048, group: 0 }, { first: 2048, len: 0, group: 1 }, { first: 2048, len: 2048, group: 2 }], groups: [...check.groups, { number: 2, incarnation: 0, leader: 255, members: [] }] } }, 'BadLayout', 'a run of no slot between two runs'],
    [{ ...base, check: { ...check, groups: [{ ...(check.groups[0] as Group), leader: 2 }, check.groups[1] as Group] } }, 'BadCode', 'a leader hint equal to the count of members'],
    // A grant (field 14): 1 or more, as the read takes it; its 0 named before a number past 2^53.
    [{ ...base, grant: 0 }, 'BadCount', 'a grant of 0'],
    [{ ...base, ask: 2 ** 53, grant: 0 }, 'BadCount', 'a grant of 0, with an ask number past 2^53'],
    [{ ...base, grant: 2 ** 53 }, 'UnsafeNumber', 'a grant past 2^53'],
    [{ ...base, grant: -1 }, 'Unencodable', 'a negative grant'],
    // The places (field 15): at most 16, rising by slot, and alone of a version, a skip and a refusal.
    [{ ...base, places: Array.from({ length: 17 }, (_, slot) => ({ slot, at: { epoch: 0, seq: 77 } })) }, 'BadCursor', '17 places'],
    [{ ...base, places: [{ slot: 2, at: { epoch: 0, seq: 77 } }, { slot: 2, at: { epoch: 0, seq: 77 } }] }, 'BadCursor', 'a place twice'],
    [{ ...base, version: { epoch: 0, seq: 77 }, places: [] }, 'BadFlags', 'places beside a version'],
    [{ ...base, skipped: true, places: [] }, 'BadFlags', 'places beside a skip'],
    [{ ...base, code: 60, reason: 'r', places: [] }, 'BadFlags', 'places on a refusal'],
    // The item (field 16): on a refusal alone.
    [{ ...base, item: 1 }, 'Unencodable', 'an item with done'],
    [{ ...base, code: 15, item: 2 ** 53 }, 'UnsafeNumber', 'an item past 2^53'],
    [{ ...base, ask: 2 ** 53, places: [{ slot: 4096, at: { epoch: 0, seq: 77 } }] }, 'BadSlot', 'a slot past the last, with an ask number past 2^53'],
  ]
  for (const [a, why, what] of cases) putRefuses(putAnswer, a, why, what)
})

// SHAPES 11.7's refusal codes, by name, as the page lists them, block by block: drawn from the
// page, not from the codec, so the code tables are checked against it.
const ELEVEN_SEVEN: Record<number, string> = {
  1: 'invalid-key', 2: 'unencodable', 3: 'bad-key', 4: 'bad-path', 5: 'bad-shape', 6: 'bad-name', 7: 'bad-arg', 8: 'field-ttl',
  9: 'bad-target', 10: 'bad-position', 11: 'too-large', 12: 'room-too-large', 13: 'cross-partition', 14: 'no-rows',
  15: 'absent-row', 16: 'absent-path', 17: 'sparse-hole', 18: 'schema', 19: 'invalid', 20: 'methods-only', 21: 'forbidden',
  22: 'no-such-method', 23: 'derived', 24: 'too-many-outputs', 25: 'stale-client', 26: 'no-undo',
  50: 'conflict', 51: 'fenced', 52: 'rule', 53: 'rule-threw', 54: 'rule-timeout', 55: 'call-diverged', 56: 'threw', 57: 'locked',
  58: 'limited', 59: 'no-answerer', 60: 'lapsed',
  70: 'read-only', 71: 'disk-full', 72: 'backpressure', 73: 'too-many-views', 74: 'too-many-keys', 75: 'busy',
  90: 'timeout', 91: 'unknown', 92: 'closed', 93: 'restored',
  100: 'not-held', 101: 'not-ready', 102: 'ended', 103: 'aborted', 104: 'expired', 105: 'bad-cursor', 106: 'redeployed',
  107: 'view-too-big', 108: 'scan-lost', 109: 'schema-changed',
  120: 'config', 121: 'config-differs', 122: 'dir-held', 123: 'wrong-project', 124: 'wrong-cluster', 125: 'bucket-collision',
  126: 'no-server-here', 127: 'unbound', 128: 'admin-only', 129: 'dir-condemned', 130: 'group-tainted', 131: 'dir-version',
  132: 'journal-unreadable',
  140: 'no-leader', 141: 'moved', 142: 'retry', 143: 'end', 144: 'gap', 145: 'stale-attempt', 146: 'empty', 147: 'dropped',
}

// SHAPES 7.5's ANSWER fields 6 to 8 and 13, and the codes each rides with, by name: retry after
// with no-leader, moved, retry and the "not now" block (70 to 89); where with moved; current
// with conflict and fenced; home incarnation with wrong-cluster.
const notNow = (code: number): boolean => code >= 70 && code <= 89
const RIDES: Record<'retryAfter' | 'where' | 'current' | 'home', (code: number) => boolean> = {
  retryAfter: (code) => notNow(code) || ['no-leader', 'moved', 'retry'].includes(ELEVEN_SEVEN[code] ?? ''),
  where: (code) => ELEVEN_SEVEN[code] === 'moved',
  current: (code) => ['conflict', 'fenced'].includes(ELEVEN_SEVEN[code] ?? ''),
  home: (code) => ELEVEN_SEVEN[code] === 'wrong-cluster',
}

test('ANSWER: each code SHAPES 11.7 names reads with the fields 7.5 gives it, and no other code reads', () => {
  assert.equal(Object.keys(ELEVEN_SEVEN).length, 78)
  const base: Answer = { ask: 3, stage: 0, code: 0, version: null, skipped: false, retryAfter: null, where: null, current: null, reason: null, result: null, check: null, home: null }
  const given = { retryAfter: 250, where: '10.0.0.2:7000', current: { epoch: 0, seq: 5 }, home: 2 }
  const fields = Object.keys(RIDES) as (keyof typeof RIDES)[]
  let named = 0
  for (let code = 0; code <= 255; code++) {
    const isNamedHere = code === 0 || ELEVEN_SEVEN[code] !== undefined
    assert.equal(isNamed(code), isNamedHere, `code ${code}`)
    // Bytes of the code with nothing after it: they read when the code carries no field, run
    // short when it carries one, and are BadCode when 11.7 does not name it.
    const bare = body('03' + '00' + hex(Uint8Array.of(code)))
    if (!isNamedHere) {
      refuses(() => readAnswer(0, bare), 'BadCode', `code ${code}`)
      putRefuses(putAnswer, { ...base, code }, 'BadCode', `code ${code}`)
      continue
    }
    named++
    const carried = fields.filter((f) => RIDES[f](code))
    for (const f of fields) assert.equal(({ retryAfter: hasRetry, where: hasWhere, current: hasCurrent, home: hasHome })[f](code), carried.includes(f), `code ${code}: ${f}`)
    if (carried.length === 0) assert.equal(readAnswer(0, bare).code, code)
    else refuses(() => readAnswer(0, bare), 'PastEnd', `code ${code}`)
    const a: Answer = { ...base, code }
    for (const f of carried) Object.assign(a, { [f]: given[f] })
    assert.deepEqual(again(putAnswer, readAnswer, a), a, `code ${code}`)
    // A field the code carries, left out, and one it does not, given: neither has bytes to say it.
    for (const f of fields) {
      putRefuses(putAnswer, { ...a, [f]: carried.includes(f) ? null : given[f] }, 'Unencodable', `code ${code}: ${f}`)
    }
  }
  assert.equal(named, 79)
})

test('the link writers refuse a text that is not a string, and a list that is not a list, as Unencodable', () => {
  const NaS = 5 as unknown as string
  const hello: Hello = { project: 'shop', version: 1, lowest: 1, role: 'client', member: ZERO, disk: new Uint8Array(16), nonce: id(5), hashes: [], folds: [] }
  putRefuses(putHello, { ...hello, project: NaS }, 'Unencodable', 'a project that is a number')
  const check = { name: 'orders', version: 1, incarnation: 0 }
  const call = ask({ kind: 'call', rows: ['u1'], item: null, call: { method: 'add', arg: 1 } })
  for (const [a, what] of [
    [ask({ check: { ...check, name: NaS } }), 'a check\'s name'],
    [{ ...call, call: { method: NaS, arg: 1 } }, 'a call\'s method'],
    [ask({ item: { kind: 'write', write: { change: { type: 'update', rows: ['u1'], path: [], at: null, value: 1 }, guard: { kind: 'lock', name: NaS, token: { epoch: 0, seq: 1 } } } } }), 'a lock\'s name'],
    // A string is not a list of steps: 'u1' would have been the two steps 'u' and '1'.
    [{ ...call, rows: 'u1' as unknown as string[] }, 'a row key that is a string'],
    [{ ...call, path: 7 as unknown as string[] }, 'a field path that is a number'],
    [ask({ item: { kind: 'write', write: { change: { type: 'update', rows: 'u1' as unknown as string[], path: [], at: null, value: 1 }, guard: { kind: 'none' } } } }), 'a change\'s key that is a string'],
  ] as [Ask, string][]) putRefuses(putAsk, a, 'Unencodable', what)
  const base: Answer = { ask: 3, stage: 0, code: 0, version: null, skipped: false, retryAfter: null, where: null, current: null, reason: null, result: null, check: null, home: null }
  const group: Group = { number: 0, incarnation: 0, leader: 0, members: [{ peer: 1n, id: id(1), address: 'a' }] }
  const layout = [{ first: 0, len: 4096, group: 0 }]
  const checkAnswer: CheckAnswer = { resource: R, version: 1, incarnation: 0, layout, groups: [group], shape: STREAM }
  assert.deepEqual(again(putAnswer, readAnswer, { ...base, check: checkAnswer }), { ...base, check: checkAnswer })
  for (const [a, what] of [
    [{ ...base, code: 141, retryAfter: 0, where: NaS }, 'a where that is a number'],
    [{ ...base, code: 56, reason: NaS }, 'a reason that is a number'],
    [{ ...base, check: { ...checkAnswer, groups: [{ ...group, members: [{ peer: 1n, id: id(1), address: NaS }] }] } }, 'an address that is a number'],
    [{ ...base, check: { ...checkAnswer, layout: {} as unknown as typeof layout } }, 'a layout that is not a list'],
    [{ ...base, check: { ...checkAnswer, groups: 'g' as unknown as Group[] } }, 'groups that are not a list'],
    [{ ...base, check: { ...checkAnswer, groups: [{ ...group, members: undefined as unknown as Group['members'] }] } }, 'members that are not a list'],
  ] as [Answer, string][]) putRefuses(putAnswer, a, 'Unencodable', what)
})

test('ANSWER: the read refuses by wire\'s names, in wire\'s order', () => {
  // Ask 3, stage, code, then the fields the flags and the code say.
  refuses(() => readAnswer(0, body('03' + '03' + '00')), 'BadCode')
  refuses(() => readAnswer(0, body('03' + '01' + '00')), 'NotZero')
  refuses(() => readAnswer(0, body('03' + '02' + '1b')), 'NotZero')
  refuses(() => readAnswer(0, body('03' + '00' + '1b')), 'BadCode')
  refuses(() => readAnswer(1, body('03' + '00' + '94')), 'BadCode')
  refuses(() => readAnswer(0, body('03' + '00' + 'ff')), 'BadCode')
  refuses(() => readAnswer(1, body('03' + '00' + '32' + '0050')), 'BadFlags')
  refuses(() => readAnswer(64, body('03' + '00' + '00')), 'BadFlags')
  refuses(() => readAnswer(0, body('03' + '00' + '00' + '00')), 'Trailing')
  // The places (field 15, flag bit 5) are the last field: none says that more was written.
  assert.deepEqual(readAnswer(32, body('03' + '00' + '00' + '00')).places, [])
  assert.deepEqual(readAnswer(48, body('03' + '00' + '00' + '02' + '01' + '0900' + '004d')).places, [{ slot: 9, at: { epoch: 0, seq: 77 } }])
  assert.equal('places' in readAnswer(0, body('03' + '00' + '00')), false)
  refuses(() => readAnswer(32, body('03' + '00' + '00')), 'PastEnd')
  refuses(() => readAnswer(32, body('03' + '00' + '00' + '11')), 'BadCursor')
  refuses(() => readAnswer(32, body('03' + '00' + '00' + '00' + '00')), 'Trailing')
  // The place of a batch's write refused (field 16) is flag bit 2 on a refusal, last: after a grant.
  assert.equal(readAnswer(4, body('03' + '00' + '0f' + '03')).item, 3)
  assert.equal(readAnswer(20, body('03' + '00' + '0f' + '8004' + '00')).item, 0)
  assert.equal(readAnswer(4, body('03' + '00' + '0f' + '03')).result, null)
  assert.equal('item' in readAnswer(0, body('03' + '00' + '0f')), false)
  refuses(() => readAnswer(4, body('03' + '00' + '0f')), 'PastEnd')
  refuses(() => readAnswer(4, body('03' + '00' + '0f' + '03' + '00')), 'Trailing')
  refuses(() => readAnswer(4, body('03' + '00' + '0f' + '80808080808080' + '10')), 'UnsafeNumber')
  // The grant (field 14, flag bit 4) comes after the rest: 1 or more, then nothing.
  assert.equal(readAnswer(16, body('03' + '00' + '00' + '8004')).grant, 512)
  assert.equal(readAnswer(0, body('03' + '00' + '00')).grant, undefined)
  refuses(() => readAnswer(16, body('03' + '00' + '00' + '00')), 'BadCount')
  refuses(() => readAnswer(16, body('03' + '00' + '00' + '00' + '00')), 'BadCount')
  refuses(() => readAnswer(16, body('03' + '00' + '00')), 'PastEnd')
  refuses(() => readAnswer(16, body('03' + '00' + '00' + '01' + '00')), 'Trailing')
  refuses(() => readAnswer(16, body('03' + '00' + '00' + '8080808080808010')), 'UnsafeNumber')
  refuses(() => readAnswer(16, body('03' + '00' + '00' + '8080808080808010' + '00')), 'Trailing')
  // A check's answer: resource, version 1, incarnation 0, the layout, the groups.
  // A run: its first slot (u16), its length (varint), its group (u16), four zero bytes. A group:
  // its number (u16), its incarnation, its members, its leader hint.
  const run = (first: string, len: string, group: string): string => first + len + group + '00000000'
  const whole = '01' + run('0000', '8020', '0000')
  const group = (number: string, members = '00', leader = 'ff'): string => number + '00' + members + leader
  const member = (peer: string): string => peer + '07'.repeat(16) + '0161'
  const check = (layout: string, groups = '01' + group('0000'), shape = '00'): Uint8Array => body('03' + '00' + '00' + '07'.repeat(16) + '01' + '00' + layout + groups + shape)
  assert.equal(readAnswer(2, check(whole))?.check?.layout[0]?.len, 4096)
  refuses(() => readAnswer(2, check('01' + '0000' + '8020' + '0000' + '00000001')), 'NotZero')
  refuses(() => readAnswer(2, check('01' + run('0100', 'ff1f', '0000'))), 'BadLayout')
  refuses(() => readAnswer(2, check('01' + run('0000', '8010', '0000'))), 'BadLayout')
  refuses(() => readAnswer(2, check('00')), 'BadLayout')
  refuses(() => readAnswer(2, check('02' + run('0000', '8010', '0000') + run('0008', '8010', '0000'))), 'BadLayout')
  // A run past the slots left, its length near 2^64: BadLayout, with nothing summed first.
  refuses(() => readAnswer(2, check('02' + run('0000', '8010', '0000') + run('0008', '9cffffffffffffffff01', '0100'), '02' + group('0000') + group('0100'))), 'BadLayout')
  refuses(() => readAnswer(2, check('01' + run('0000', 'ffffffffffffffffff02', '0000'))), 'BigVarint')
  // The slot version's NotZero is seen before the run's layout.
  refuses(() => readAnswer(2, check('01' + '0000' + '00' + '0000' + '00000001')), 'NotZero')
  refuses(() => readAnswer(2, check(whole, '01' + group('0000', '00', '00'))), 'BadCode')
  assert.equal(readAnswer(2, check(whole))?.check?.groups[0]?.leader, 255)
  // What rows it holds: one of three, and always there.
  assert.equal(readAnswer(2, check(whole, undefined, '02'))?.check?.shape, GROUPED)
  refuses(() => readAnswer(2, check(whole, undefined, '03')), 'BadCode')
  refuses(() => readAnswer(2, check(whole, undefined, '')), 'PastEnd')
  // Groups rise; members rise by peer id; each run's group is listed.
  const halves = '02' + run('0000', '8010', '0000') + run('0008', '8010', '0100')
  assert.equal(readAnswer(2, check(halves, '02' + group('0000') + group('0100')))?.check?.groups.length, 2)
  refuses(() => readAnswer(2, check(halves, '02' + group('0100') + group('0000'))), 'BadLayout')
  refuses(() => readAnswer(2, check(halves, '03' + group('0000') + group('0000') + group('0100'))), 'BadLayout')
  refuses(() => readAnswer(2, check(halves, '01' + group('0000'))), 'BadLayout')
  refuses(() => readAnswer(2, check(whole, '01' + group('0000', '02' + member('0200000000000000') + member('0100000000000000')))), 'BadLayout')
  refuses(() => readAnswer(2, check(whole, '01' + group('0000', '02' + member('0100000000000000') + member('0100000000000000')))), 'BadLayout')
  assert.equal(readAnswer(2, check(whole, '01' + group('0000', '02' + member('0100000000000000') + member('0200000000000000'), '01')))?.check?.groups[0]?.members.length, 2)
  // A run whose group is unlisted is found only once every group is read, so a later group's
  // own fault comes first, as in wire.
  refuses(() => readAnswer(2, check('01' + run('0000', '8020', '0500'), '02' + group('0000') + group('0100', '00', '00'))), 'BadCode')
  refuses(() => readAnswer(2, check('01' + run('0000', '8020', '0500'), '02' + group('0100') + group('0000'))), 'BadLayout')
  // A retry after past 2^53: refused UnsafeNumber, but a trailing byte is named first.
  const wide = (tail: string): Uint8Array => write((w) => { w.raw(bytes('03' + '00' + '8c')); w.varintBig(2n ** 53n); w.raw(bytes(tail)) })
  refuses(() => readAnswer(0, wide('')), 'UnsafeNumber')
  refuses(() => readAnswer(0, wide('00')), 'Trailing')
  // A home incarnation past 2^53 (field 13), the same.
  const home = (tail: string): Uint8Array => body('03' + '00' + '7c' + '8080808080808010' + tail)
  refuses(() => readAnswer(0, home('')), 'UnsafeNumber')
  refuses(() => readAnswer(0, home('00')), 'Trailing')
  // Each other field kept as a JavaScript number, the same: the ask number, the check's
  // incarnation and a group's.
  const W53 = '8080808080808010'
  const numbered = (f: { ask?: string, incarnation?: string, group?: string }, tail = ''): Uint8Array =>
    body((f.ask ?? '03') + '00' + '00' + '07'.repeat(16) + '01' + (f.incarnation ?? '00') + whole + '01' + '0000' + (f.group ?? '00') + '00' + 'ff' + '00' + tail)
  for (const f of [{ ask: W53 }, { incarnation: W53 }, { group: W53 }]) {
    assert.equal(readAnswer(2, numbered(Object.fromEntries(Object.keys(f).map((k) => [k, '01'])))).check?.groups.length, 1)
    refuses(() => readAnswer(2, numbered(f)), 'UnsafeNumber', JSON.stringify(f))
    refuses(() => readAnswer(2, numbered(f, '00')), 'Trailing', JSON.stringify(f))
  }
  // A group's incarnation of 2^53, then a later group's leader past its members: BadCode.
  refuses(() => readAnswer(2, check(halves, '02' + '0000' + W53 + '00' + 'ff' + group('0100', '00', '00'))), 'BadCode')
  // Two faults in one group: its leader past its members, and its number falling. wire reads
  // the leader within the group, so BadCode.
  refuses(() => readAnswer(2, check(halves, '02' + group('0100') + group('0000', '00', '00'))), 'BadCode')
  // An unlisted run's group is found only once every group is read: here group 1 is a run's
  // and is not listed, group 2 reads, and group 3's own fault is named, whatever it is.
  const gap = (third: string): Uint8Array => check(halves, '03' + group('0000') + group('0200') + third)
  refuses(() => readAnswer(2, gap(group('0300', '00', '00'))), 'BadCode')
  refuses(() => readAnswer(2, gap('0300' + '00' + '01' + '0100000000000000' + '07'.repeat(16) + '01ff' + 'ff')), 'NotUtf8')
  refuses(() => readAnswer(2, gap('0300' + '00')), 'PastEnd')
  refuses(() => readAnswer(2, gap(group('0300'))), 'BadLayout')
  // Bounds: a run of no slot between two legal runs; a leader hint equal to the count of members.
  refuses(() => readAnswer(2, check('03' + run('0000', '8010', '0000') + run('0008', '00', '0100') + run('0008', '8010', '0200'), '03' + group('0000') + group('0100') + group('0200'))), 'BadLayout')
  refuses(() => readAnswer(2, check(whole, '01' + group('0000', '01' + member('0100000000000000'), '01'))), 'BadCode')
  assert.equal(readAnswer(2, check(whole, '01' + group('0000', '01' + member('0100000000000000'), '00')))?.check?.groups[0]?.leader, 0)
})
