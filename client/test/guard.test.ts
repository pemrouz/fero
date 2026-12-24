// Guards at issue (spec/SURFACE.md 5.5, 5.11, 5.13, 5.16): each kind on the wire, and what is refused.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { op } from '../src/index.ts'
import { versionText } from '../src/codec/version.ts'
import { encodeAskItem } from '../src/codec/ask.ts'
import { Writer } from '../src/codec/num.ts'
import { putValue } from '../src/codec/value.ts'
import { deep, fails, keyIn, lastWrite, opened, Script, settle, type Any } from './script.ts'

// ---- A version ----

test('a version guard takes the version\'s text and goes out as field 15 kind 1, its epoch and sequence (SHAPES 3.2)', async () => {
  const s = new Script()
  const f = await opened(s)
  await f.set([keyIn(0)], 1, { if: { version: versionText(1, 5) } })
  assert.deepEqual(lastWrite(s).write.guard, { kind: 'version', version: { epoch: 1, seq: 5 } })
  await f.set([keyIn(0)], 1, { if: { version: versionText(65_535, 2 ** 47 - 1) } })
  assert.deepEqual(lastWrite(s).write.guard, { kind: 'version', version: { epoch: 65_535, seq: 2 ** 47 - 1 } }, 'past 2^53 too: no number is made')
})

test('a version guard that is not one version\'s one text is refused bad-position at issue, and nothing is sent', async () => {
  const s = new Script()
  const f = await opened(s)
  const n = s.kind('write').length
  for (const v of [2 ** 47 + 5, 5, '', '5', '15X', '205', '1I', '1i', '1 ', 'ZZZZZZZZZZZZZZ', null, undefined, {}, 5n]) {
    const e = await fails(f.set([keyIn(0)], 1, { if: { version: v } }))
    assert.deepEqual([e.code, e.outcome], ['bad-position', 'refused'], String(v))
    assert.ok(e.hint.length > 0)
  }
  assert.equal(s.kind('write').length, n)
})

// ---- Absent, present, equals, expired ----

test('C5 and A2\'s C2: if: { absent: true } goes out as guard kind 3, and present as kind 4, on a row\'s lens and a field\'s; any if but the six built is bad-arg (spec/SURFACE.md 5.5 pick 5, 5.6 pick 12, 5.11, 5.13 pick 10, 5.16 pick 4)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  await f.set([k], 1, { if: { absent: true } })
  assert.deepEqual(lastWrite(s).write.guard, { kind: 'absent' })
  await f.set([k], 2, { if: { present: true } })
  assert.deepEqual(lastWrite(s).write.guard, { kind: 'present' })
  await f.remove([k], { if: { present: true } })
  assert.deepEqual([lastWrite(s).write.change.type, lastWrite(s).write.guard], ['remove', { kind: 'present' }])
  await f.remove([k], { if: { absent: true } })
  assert.deepEqual([lastWrite(s).write.change.type, lastWrite(s).write.guard], ['remove', { kind: 'absent' }])
  // On a field's lens each tests the field at the leader (`field-guards.1`): the same kinds go.
  for (const one of ['absent', 'present'] as const) {
    await f.set([k, 'n'], 1, { if: { [one]: true } })
    assert.deepEqual([lastWrite(s).write.change.path, lastWrite(s).write.guard], [['n'], { kind: one }], `a field write, ${one}`)
    await (f.data as Any)[k].a.b.remove({ if: { [one]: true } })
    assert.deepEqual([lastWrite(s).write.change.type, lastWrite(s).write.change.path, lastWrite(s).write.guard], ['remove', ['a', 'b'], { kind: one }], `a field remove, ${one}`)
  }
  const n = s.kind('write').length
  for (const cond of [{ absent: false }, { present: false }, { absent: 1 }, { absent: 'true' }, { absent: true, version: versionText(0, 1) },
    { absent: true, present: true }, { equals: 1, version: versionText(0, 1) }, { equals: 1, absent: true }, { lock: 'x' }, { expired: false }, { expired: 1 },
    { expired: true, absent: true }, {}, null, 5]) {
    const e = await fails(f.set([k], 1, { if: cond }))
    assert.equal(e.code, 'bad-arg', JSON.stringify(cond))
    for (const named of [/if: \{ version \}/, /if: \{ absent: true \}/, /if: \{ present: true \}/, /if: \{ expired: true \}/, /if: \{ equals: value \}/, /if: \{ lock: \{ name, token \} \}/]) {
      assert.match(e.hint, named, 'the hint names the six conditions built')
    }
  }
  assert.equal(s.kind('write').length, n, 'nothing sent')
})

test('C5: the wire\'s guard kinds are 3 for absent and 4 for present (SHAPES 7.5 field 15)', () => {
  const k = keyIn(0)
  const tail = (kind: 'none' | 'absent' | 'present'): number[] => {
    const b = encodeAskItem({ kind: 'write', write: { change: { type: 'update', rows: [k], path: [], at: null, value: 1 }, guard: { kind }, marked: false } }).bytes
    return [...b]
  }
  const none = tail('none')
  const at = (kind: 'absent' | 'present'): number => {
    const b = tail(kind)
    let i = 0
    while (i < none.length && b[i] === none[i]) i++
    return b[i] as number
  }
  assert.equal(at('absent'), 3)
  assert.equal(at('present'), 4)
})

test('C5: a refused absent or present rejects conflict, its current the row\'s version as text', async () => {
  const s = new Script()
  const f = await opened(s)
  s.auto.writes = false
  const k = keyIn(0)
  const h = f.set([k], 1, { if: { absent: true } })
  await settle()
  s.reply(s.last(), { code: 50, current: { epoch: 2, seq: 9 } })
  s.flush()
  const e = await fails(h)
  assert.deepEqual([e.code, e.current], ['conflict', versionText(2, 9)])
  const g = f.set([k], 1, { if: { present: true } })
  await settle()
  s.reply(s.last(), { code: 50, current: { epoch: 0, seq: 0 } })
  s.flush()
  const e2 = await fails(g)
  assert.deepEqual([e2.code, e2.current], ['conflict', versionText(0, 0)], 'a row never written: (0, 0)')
})

test('C2 (spec/SURFACE.md 5.11): if: { equals: v } goes out as guard kind 2 with v\'s bytes, on a row\'s lens, a field\'s lens and a batch\'s item, undefined among them; a v the codec refuses is unencodable, nothing sent', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const v = { b: [1, 'x', { c: null }], a: new Uint8Array([7, 8]) }
  await f.set([k], 1, { if: { equals: v } })
  assert.deepEqual(lastWrite(s).write.guard, { kind: 'equals', value: v }, 'a row\'s lens')
  await (f.data as Any)[k].set(2, { if: { equals: undefined } })
  assert.deepEqual(lastWrite(s).write.guard, { kind: 'equals', value: undefined }, 'undefined, through the lens')
  assert.ok(Object.hasOwn(lastWrite(s).write.guard, 'value'), 'undefined is sent as a value')
  await (f.data as Any)[k].n.set(5, { if: { equals: 4 } })
  assert.deepEqual([lastWrite(s).write.change.path, lastWrite(s).write.guard], [['n'], { kind: 'equals', value: 4 }], 'a field\'s lens')
  await (f.data as Any)[k].a.b.remove({ if: { equals: 'x' } })
  assert.deepEqual([lastWrite(s).write.change.type, lastWrite(s).write.guard], ['remove', { kind: 'equals', value: 'x' }], 'a field remove')
  await f.batch([{ key: [k, 'a'], value: 1, if: { equals: v } }, { key: [k, 'b'], remove: true, if: { equals: undefined } }])
  const items = [s.last().ask.item, ...(s.last().ask.more ?? [])].map((i) => (i !== null && i.kind === 'write' ? i.write.guard : null))
  assert.deepEqual(items, [{ kind: 'equals', value: v }, { kind: 'equals', value: undefined }], 'a batch\'s items')
  // The bytes: kind 2, then v as SHAPES 4 puts it, where the guard sits (SHAPES 7.5 field 15).
  const item = (guard: Any): number[] => [...encodeAskItem({ kind: 'write', write: { change: { type: 'update', rows: [k], path: [], at: null, value: 1 }, guard, marked: false } }).bytes]
  for (const operand of [v, undefined, null, 4, 'x']) {
    const none = item({ kind: 'none' })
    const eq = item({ kind: 'equals', value: operand })
    let i = 0
    while (i < none.length && eq[i] === none[i]) i++
    const w = new Writer(64)
    putValue(w, operand)
    assert.deepEqual(eq.slice(i, i + 1 + w.n), [2, ...w.copy()], `kind 2 and the bytes of ${String(operand)}`)
    assert.equal(eq.length, none.length + w.n, 'the operand alone added')
  }
  // A v the codec refuses: unencodable, on a write and on a batch's item; nothing sent.
  const n = s.kind('write').length
  for (const bad of [() => 1, 1n, new Date(0), deep(61), { a: op.incr(1) }]) {
    const e = await fails(f.set([k], 1, { if: { equals: bad } }))
    assert.deepEqual([e.code, e.outcome], ['unencodable', 'refused'], String(bad))
    const b = await fails(f.batch([{ key: [k, 'a'], value: 1 }, { key: [k, 'b'], value: 1, if: { equals: bad } }]))
    assert.equal(b.code, 'unencodable', `a batch's item, ${String(bad)}`)
  }
  assert.equal(s.kind('write').length, n, 'nothing sent')
})

test('C3: if: { expired: true } goes out as guard kind 6 on a row\'s lens, a field\'s lens and a remove (judged-writes.1; spec/SURFACE.md 5.13 pick 10)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const data = f.data as Any
  await data[k].set({ n: 1 }, { if: { expired: true } })
  assert.deepEqual(lastWrite(s).write.guard, { kind: 'expired' }, 'a row\'s lens')
  await data[k].n.set(2, { if: { expired: true } })
  assert.deepEqual([lastWrite(s).write.change.path, lastWrite(s).write.guard], [['n'], { kind: 'expired' }], 'a field\'s lens')
  await f.remove([k], { if: { expired: true } })
  assert.deepEqual([lastWrite(s).write.change.type, lastWrite(s).write.guard], ['remove', { kind: 'expired' }], 'a remove')
  await f.set([k], 1, { if: { expired: true }, ttl: '1h' })
  assert.deepEqual([lastWrite(s).write.guard, lastWrite(s).write.ttl], [{ kind: 'expired' }, 3_600_000], 'with a ttl')
})

// ---- A lock (spec/SURFACE.md 5.16 pick 4) ----

/** The guard kinds a write and a batch's items went out with, the last ask's. */
const guards = (s: Script): unknown[] => [s.last().ask.item, ...(s.last().ask.more ?? [])].map((i) => (i !== null && i.kind === 'write' ? i.write.guard : null))

test('L1: if: { lock: { name, token } } goes out as guard kind 5, the name as text and the token as one version\'s position, on a row\'s lens, a field\'s, a remove, an op, a batch\'s items and a touch (spec/SURFACE.md 5.16 pick 4; SHAPES 7.5 field 15)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const data = f.data as Any
  const lock = { name: 'job', token: versionText(1, 5) }
  const want = { kind: 'lock', name: 'job', token: { epoch: 1, seq: 5 } }
  await f.set([k], { n: 1 }, { if: { lock } })
  assert.deepEqual(lastWrite(s).write.guard, want, 'a row\'s set')
  await data[k].n.set(2, { if: { lock } })
  assert.deepEqual([lastWrite(s).write.change.path, lastWrite(s).write.guard], [['n'], want], 'a field\'s lens')
  await data[k].n.remove({ if: { lock } })
  assert.deepEqual([lastWrite(s).write.change.type, lastWrite(s).write.guard], ['remove', want], 'a field remove')
  await f.remove([k], { if: { lock } })
  assert.deepEqual([lastWrite(s).write.change.type, lastWrite(s).write.guard], ['remove', want], 'a row remove')
  await data[k].n.set(op.incr(1), { if: { lock } })
  assert.deepEqual([lastWrite(s).write.op, lastWrite(s).write.guard], [{ kind: 'add' }, want], 'an op')
  await f.batch([{ key: [k, 'a'], value: 1, if: { lock } }, { key: [k, 'b'], remove: true }, { key: [k, 'c'], value: 3, if: { lock: { name: 'other', token: versionText(0, 1) } } }])
  assert.deepEqual(guards(s), [want, { kind: 'none' }, { kind: 'lock', name: 'other', token: { epoch: 0, seq: 1 } }], 'a batch\'s items, each its own')
  await f.touch([k], { ttl: 5, if: { lock } })
  assert.deepEqual([lastWrite(s).write.op, lastWrite(s).write.guard], [{ kind: 'touch' }, want], 'a touch')
  await f.set([k], 1, { if: { lock: { name: '', token: versionText(65_535, 2 ** 47 - 1) } } })
  assert.deepEqual(lastWrite(s).write.guard, { kind: 'lock', name: '', token: { epoch: 65_535, seq: 2 ** 47 - 1 } }, 'an empty name, and a token past 2^53: no number is made')
  // The bytes: kind 5, the name as text, then the token's two numbers, where the guard sits.
  const item = (guard: Any): number[] => [...encodeAskItem({ kind: 'write', write: { change: { type: 'update', rows: [k], path: [], at: null, value: 1 }, guard, marked: false } }).bytes]
  const none = item({ kind: 'none' })
  const locked = item(want)
  let i = 0
  while (i < none.length && locked[i] === none[i]) i++
  assert.deepEqual(locked.slice(i), [5, 3, ...new TextEncoder().encode('job'), 1, 5], 'kind 5, the name, the token')
})

test('L1: a lock whose token is not one version\'s one text is refused bad-position at issue, as if: { version } is, and nothing is sent', async () => {
  const s = new Script()
  const f = await opened(s)
  const n = s.kind('write').length
  for (const v of [2 ** 47 + 5, 5, '', '5', '15X', '205', '1I', '1i', '1 ', 'ZZZZZZZZZZZZZZ', null, undefined, {}, 5n]) {
    const e = await fails(f.set([keyIn(0)], 1, { if: { lock: { name: 'job', token: v } } }))
    assert.deepEqual([e.code, e.outcome], ['bad-position', 'refused'], String(v))
    assert.match(e.message, /if: \{ lock \}/)
    const b = await fails(f.batch([{ key: [keyIn(0)], value: 1 }, { key: [keyIn(0), 'a'], value: 1, if: { lock: { name: 'job', token: v } } }]))
    assert.equal(b.code, 'bad-position', `a batch's item, ${String(v)}`)
  }
  assert.equal(s.kind('write').length, n)
})

test('L1: any other lock form is bad-arg at issue, and a name the codec cannot write is unencodable; nothing is sent', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const v = versionText(0, 1)
  const n = s.kind('write').length
  for (const lock of ['x', null, 5, [], ['job', v], {}, { name: 'job' }, { token: v }, { name: 1, token: v }, { name: null, token: v },
    { name: ['job'], token: v }, { name: 'job', token: v, x: 1 }, { name: 'job', token: v, version: v }]) {
    const e = await fails(f.set([k], 1, { if: { lock } }))
    assert.deepEqual([e.code, e.outcome], ['bad-arg', 'refused'], JSON.stringify(lock))
    assert.match(e.hint, /if: \{ lock: \{ name, token \} \}/, JSON.stringify(lock))
  }
  const e = await fails(f.set([k], 1, { if: { lock: { name: 'job', token: v }, version: v } }))
  assert.equal(e.code, 'bad-arg', 'a lock beside another condition')
  const u = await fails(f.set([k], 1, { if: { lock: { name: '\uD800', token: v } } }))
  assert.deepEqual([u.code, u.outcome], ['unencodable', 'refused'], 'a lone surrogate')
  assert.equal(s.kind('write').length, n)
})

test('L1: a write or a batch refused fenced rejects with a FeroError whose current is the fence, as its text (spec/SURFACE.md 5.16 pick 4)', async () => {
  const s = new Script()
  const f = await opened(s)
  s.auto.writes = false
  const k = keyIn(0)
  const lock = { name: 'job', token: versionText(0, 2) }
  const h = f.set([k], 1, { if: { lock } })
  await settle()
  s.reply(s.last(), { code: 51, current: { epoch: 0, seq: 9 } })
  s.flush()
  const e = await fails(h)
  assert.deepEqual([e.code, e.outcome, e.current], ['fenced', 'refused', versionText(0, 9)])
  const b = f.batch([{ key: [k], value: 1, if: { lock } }, { key: [k, 'a'], value: 2 }])
  await settle()
  s.reply(s.last(), { code: 51, current: { epoch: 3, seq: 4 } })
  s.flush()
  const be = await fails(b)
  assert.deepEqual([be.code, be.outcome, be.current], ['fenced', 'refused', versionText(3, 4)])
})

test('L1: a repeat of a logged fenced, whose answer carries current (0, 0), rejects with no current (SHAPES 7.5 field 8)', async () => {
  const s = new Script()
  const f = await opened(s)
  s.auto.writes = false
  const lock = { name: 'job', token: versionText(0, 2) }
  for (const write of [() => f.set([keyIn(0)], 1, { if: { lock } }), () => f.batch([{ key: [keyIn(0)], value: 1, if: { lock } }, { key: [keyIn(0), 'a'], value: 2 }])]) {
    const h = write()
    await settle()
    const g = s.last()
    assert.ok(g.ask.ask < 128, 'an ask number of one byte')
    // An ANSWER as the server writes a repeat's: code 51, and field 8 written (0, 0), as no
    // current is (crates/wire/src/answer.rs).
    s.bytes(g.link, Uint8Array.of(0x21, 0x00, 0x06, 0x00, 0x00, 0x00, g.ask.ask, 0x00, 0x33, 0x00, 0x00, 0x00))
    g.answered = true
    s.flush()
    const e = await fails(h)
    assert.deepEqual([e.code, e.outcome, e.current], ['fenced', 'refused', undefined])
  }
})
