// What an answer does to an attempt (client DESIGN 2.4's table, row by row; C-answer in 5.3): for a
// write, a call and a stream the caller gives, with the holes. Each marker of attempt.ts, call.ts,
// route.ts and error.ts has a test in this file, `wait`, `stream`, `call` or `mark` that goes red
// with it switched off.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { GAP_MS } from '../src/attempts.ts'
import { NOT_NOW_MS } from '../src/route.ts'
import { FeroError } from '../src/error.ts'
import { type Ack, type Handle } from '../src/handle.ts'
import { versionText } from '../src/codec/version.ts'
import { open } from '../src/index.ts'
import { answer, codeOf, keyIn, layout, manual, notNow, nowhere, opened, rejection, Script, sent, settle, settled, slotMate, slotOfAsk, type Any } from './script.ts'

// ---- Done ----

test('done resolves a write with its version; done and skipped, with skipped and no version', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  const a = f.set([k], 1)
  const b = f.set([k, 'n'], 2)
  await settle()
  await answer(s, s.got[s.got.length - 2]!, { version: { epoch: 0, seq: 9 } })
  await answer(s, s.last(), { skipped: true })
  const [x, y] = [await a, await b]
  assert.deepEqual([x.version, x.skipped], [versionText(0, 9), undefined])
  assert.equal(x.version, '19', 'the version is its text (SHAPES 3.2)')
  assert.deepEqual([y.version, y.skipped], [undefined, true])
  assert.deepEqual([Object.keys(x), Object.keys(y)], [['key', 'version'], ['key', 'skipped']], 'it has the fields it was given alone')
})

// ---- Gap ----

test('gap: the write goes again at the next tick with every lower open write of its stream and slot, in order (stream-numbers.6)', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  f.set([k, 'a'], 1)
  f.set([k, 'b'], 2)
  const w3 = f.set([k, 'c'], 3)
  f.set([keyIn(0, 1)], 4)
  await settle()
  const n = s.got.length
  await answer(s, s.got[n - 2]!, { code: 144 })
  assert.deepEqual(sent(s, n), [], 'not in the turn the gap came')
  s.tick(GAP_MS)
  assert.deepEqual(sent(s, n), [[1, 1, 'a'], [2, 1, 'a'], [3, 1, 'a']])
  await answer(s, s.last(), { version: { epoch: 0, seq: 3 } })
  assert.equal((await w3).version, versionText(0, 3))
})

test('gap on a call: it goes again alone; gap on a write leaves a lower call that is out', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  // The call before is on another row, so no ask here waits for its end.
  ;(f.data as Any)[slotMate(k)].ping(1)
  f.set([k], 2)
  ;(f.data as Any)[k].ping(3)
  await settle()
  const [c1, w2, c3] = s.got.slice(-3)
  let n = s.got.length
  await answer(s, w2!, { code: 144 })
  s.tick(GAP_MS)
  assert.deepEqual(sent(s, n), [[2, 1, 'a']], 'the call out is not sent again')
  n = s.got.length
  await answer(s, c3!, { code: 144 })
  s.tick(GAP_MS)
  assert.deepEqual(sent(s, n), [[3, 1, 'a']], 'the call goes again alone')
  assert.equal(c1!.answered, false)
})

test('a write behind another row\'s call that is out meets gap again and again: one copy a tick, none in the same turn', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  ;(f.data as Any)[slotMate(k)].ping(1)
  f.set([k], 2)
  await settle()
  for (let i = 0; i < 5; i++) {
    const n = s.kind('write').length
    await answer(s, s.last(), { code: 144 })
    assert.equal(s.kind('write').length, n, 'not again in the turn the gap came')
    s.tick(GAP_MS)
    assert.equal(s.kind('write').length, n + 1, 'again at the next tick')
  }
  assert.equal(s.now, 5 * GAP_MS)
})

// ---- Moved, and unknown ----

test('moved: where becomes the group\'s leader, and the write goes again there (route-smart.1)', async () => {
  const { s, f } = await manual()
  const h = f.set([keyIn(0)], 1)
  await settle()
  const n = s.got.length
  await answer(s, s.last(), { code: 141, where: 'c', retryAfter: 0 })
  assert.deepEqual(sent(s, n), [[1, 1, 'c']])
  s.check = layout(2, 1)
  await answer(s, s.last(), { version: { epoch: 0, seq: 1 } })
  await h
  f.set([keyIn(0, 1)], 2)
  await settle()
  assert.equal(s.last().address, 'c', 'the next write of the group goes to the new leader')
})

test('a write done while no leader is known: the server that answered is asked who leads, once at a time, and the next write goes there', async () => {
  const s = new Script()
  s.check = layout(255, 255)
  s.auto.writes = false
  const f: Any = await opened(s)
  const all = Promise.all([f.set([keyIn(0)], 1), f.set([keyIn(0, 1)], 2)])
  await settle()
  // A follower passes a write on to the leader, and its done names nobody.
  const [a, b] = s.kind('write')
  const from = a!.address
  const hints = s.kind('hint').length
  s.auto.hints = false
  await answer(s, a!, { version: { epoch: 0, seq: 1 } })
  await answer(s, b!, { version: { epoch: 0, seq: 2 } })
  await all
  const asked = s.kind('hint').slice(hints)
  assert.deepEqual(asked.map((g) => [g.address, g.ask.check?.name]), [[from, 'orders']])
  s.check = layout(2, 1)
  s.reply(asked[0]!, { code: 0 })
  s.flush()
  s.pump()
  f.set([keyIn(0)], 3)
  await settle()
  assert.equal(s.last().address, 'c')
  // A leader is known: nobody is asked.
  await answer(s, s.last(), { version: { epoch: 0, seq: 3 } })
  assert.equal(s.kind('hint').length, hints + 1)
})

test('unknown on a write: again after 50 ms, with the same number, and at once at a new leader of its group (2.4)', async () => {
  {
    const { s, f } = await manual()
    const h = f.set([keyIn(0)], 1)
    await settle()
    const n = s.got.length
    await answer(s, s.last(), { code: 91 })
    s.tick(NOT_NOW_MS - 1)
    assert.deepEqual(sent(s, n), [])
    s.tick(1)
    assert.deepEqual(sent(s, n), [[1, 1, 'a']])
    assert.equal(await settled(h), false)
  }
  {
    const { s, f } = await manual()
    f.set([keyIn(0)], 1)
    f.set([keyIn(0, 1)], 2)
    await settle()
    const [a, b] = s.kind('write')
    await answer(s, a!, { code: 91 })
    const n = s.got.length
    await answer(s, b!, { code: 141, where: 'c', retryAfter: 0 })
    const went = s.got.slice(n).map((g) => [slotOfAsk(g.ask), g.ask.copy, g.address])
    assert.ok(went.some((x) => x[0] === slotOfAsk(a!.ask) && x[1] === 1 && x[2] === 'c'), 'it went at once, to the new leader')
  }
})

// ---- A refusal, and when it is a hole ----

test('a refusal on copy 0 rejects with a FeroError and makes its number a hole (client-sessions.7; stream-numbers.2; error-shape.1)', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  const h = f.set([k, 'n'], 1)
  await settle()
  await answer(s, s.last(), { code: 19, reason: 'n must be even' })
  const e = await rejection(h)
  assert.ok(e instanceof FeroError)
  assert.deepEqual([e.code, e.outcome, e.resource, e.key, e.reason], ['invalid', 'refused', 'orders', [k, 'n'], 'n must be even'])
  assert.ok(e.hint.length > 0)
  f.set([k], 2)
  await settle()
  assert.deepEqual([s.last().ask.numbers.number, s.last().ask.numbers.before], [2, 0])
})

test('a refusal on a later copy is logged: no hole', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  const h = f.set([k], 1)
  await settle()
  await notNow(s, s.last(), 142)
  await answer(s, s.last(), { code: 50, current: { epoch: 0, seq: 4 } })
  const e = await rejection(h) as FeroError
  assert.deepEqual([e.code, e.current], ['conflict', versionText(0, 4)], 'current is a version\'s text')
  f.set([k], 2)
  await settle()
  assert.equal(s.last().ask.numbers.before, 1)
})

test('a block-90 code from the server: outcome unknown, since a copy left', async () => {
  const { s, f } = await manual()
  const h = f.set([keyIn(0)], 1)
  await settle()
  await answer(s, s.last(), { code: 90 })
  assert.deepEqual(await codeOf(h), ['timeout', 'unknown'])
})

test('wrong-cluster on any copy: the next server is asked, and the last one\'s is final, and a hole', async () => {
  const { s, f } = await manual()
  const k = keyIn(1)
  const h = f.set([k], 1)
  await settle()
  await notNow(s, s.last(), 142)
  await nowhere(s, h)
  assert.deepEqual(await codeOf(h), ['wrong-cluster', 'refused'])
  f.set([k], 2)
  await settle()
  assert.equal(s.last().ask.numbers.before, 0)
})

test('wrong-cluster on a later copy, after a copy that may have been taken: outcome unknown', async () => {
  const { s, f } = await manual()
  const h = f.set([keyIn(1)], 1)
  await settle()
  s.drop(s.linkTo('b'))
  await settle()
  assert.deepEqual([s.last().address, s.last().ask.copy], ['c', 1])
  await nowhere(s, h)
  assert.deepEqual(await codeOf(h), ['wrong-cluster', 'unknown'], 'copy 0 left and was never answered')
})

test('a not-now code (70 to 89) on a later copy: outcome unknown once an earlier copy may have been taken, and its retry-after', async () => {
  const { s, f } = await manual()
  const h = f.set([keyIn(0)], 1)
  await settle()
  s.tick(s.client.span)
  assert.equal(s.last().ask.copy, 1, 'copy 0 had no answer in the resend span')
  await answer(s, s.last(), { code: 75, retryAfter: 120 })
  const e = await rejection(h) as FeroError
  assert.deepEqual([e.code, e.outcome, e.retryAfter], ['busy', 'unknown', 120])
})

test('a not-now code on copy 0: outcome refused, its retry-after, and a hole', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  const h = f.set([k], 1)
  await settle()
  await answer(s, s.last(), { code: 72, retryAfter: 30 })
  const e = await rejection(h) as FeroError
  assert.deepEqual([e.code, e.outcome, e.retryAfter], ['backpressure', 'refused', 30])
  assert.match(e.hint, /retryAfter/)
  f.set([k], 2)
  await settle()
  assert.deepEqual([s.last().ask.numbers.number, s.last().ask.numbers.before], [2, 0])
})

test('a not-now code on a later copy makes its number a hole: the server never logs it (client-sessions.7; the server page 2.5)', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  const h = f.set([k], 1)
  await settle()
  s.tick(s.client.span)
  assert.equal(s.last().ask.copy, 1, 'copy 0 had no answer in the resend span')
  await answer(s, s.last(), { code: 72, retryAfter: 30 })
  assert.deepEqual(await codeOf(h), ['backpressure', 'unknown'])
  f.set([k], 2)
  await settle()
  assert.deepEqual([s.last().ask.numbers.number, s.last().ask.numbers.before], [2, 0], 'no later write names it before')
})

test('bad-key, absent-path and sparse-hole on copy 0 of a plain write: refused and a hole, as any final refusal (client-sessions.7; V5-59)', async () => {
  for (const [code, name] of [[3, 'bad-key'], [16, 'absent-path'], [17, 'sparse-hole']] as const) {
    const { s, f } = await manual()
    const k = keyIn(0)
    const h = f.set([k, 'b', 'x'], 1)
    await settle()
    await answer(s, s.last(), { code })
    assert.deepEqual(await codeOf(h), [name, 'refused'])
    f.set([k], 2)
    await settle()
    assert.deepEqual([s.last().ask.numbers.number, s.last().ask.numbers.before], [2, 0])
  }
})

// ---- `bad-shape`, the kernel's answer for a field write below bytes (V5-50) ----

test('bad-shape, the kernel\'s answer for a field write below bytes, on copy 0: refused and a hole (client-sessions.7; V5-50)', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  const h = f.set([k, 'b', 'x'], 1)
  await settle()
  await answer(s, s.last(), { code: 5 })
  assert.deepEqual(await codeOf(h), ['bad-shape', 'refused'])
  f.set([k], 2)
  await settle()
  assert.deepEqual([s.last().ask.numbers.number, s.last().ask.numbers.before], [2, 0])
})

test('bad-shape on a later copy, after a copy that may have been taken: refused, and no hole (client-sessions.7; V5-50)', async () => {
  const { s, f } = await manual()
  const k = keyIn(1)
  const h = f.set([k, 'b', 'x'], 1)
  await settle()
  s.drop(s.linkTo('b'))
  await settle()
  assert.deepEqual([s.last().address, s.last().ask.copy], ['c', 1])
  await answer(s, s.last(), { code: 5 })
  assert.deepEqual(await codeOf(h), ['bad-shape', 'refused'], 'the resend\'s refusal is logged: copy 0, if it comes, meets it')
  f.set([k], 2)
  await settle()
  assert.deepEqual([s.last().ask.numbers.number, s.last().ask.numbers.before], [2, 1], 'the logged refusal is no hole')
})

test('bad-shape on a later copy, every earlier copy answered not taken: refused, and no hole (V5-50)', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  const h = f.set([k, 'b', 'x'], 1)
  await settle()
  await notNow(s, s.last(), 142)
  assert.equal(s.last().ask.copy, 1)
  await answer(s, s.last(), { code: 5 })
  assert.deepEqual(await codeOf(h), ['bad-shape', 'refused'])
  f.set([k], 2)
  await settle()
  assert.deepEqual([s.last().ask.numbers.number, s.last().ask.numbers.before], [2, 1])
})

// ---- `no-rows`, a stream's leader's answer (spec/SURFACE.md 5.18) ----

test('a leader\'s no-rows reaches the app as no-rows with what it names and its hint, refused, on copy 0 a hole and on a resend none (stream-rows.1; client-sessions.7)', async () => {
  const forms = [[(f: Any) => f.set([keyIn(0), 'n'], 1), false], [(f: Any) => f.remove([keyIn(0)]), false], [(f: Any) => f.data[keyIn(0)].touch({ ttl: 5 }), true], [(f: Any) => f.set([keyIn(0)], 1, { if: { present: true } }), true]] as const
  for (const [write, resend] of forms) {
    const { s, f } = await manual()
    const h = write(f) as Handle<Ack>
    await settle()
    if (resend) await notNow(s, s.last(), 142)
    await answer(s, s.last(), { code: 14 })
    const e = await rejection(h) as FeroError
    assert.deepEqual([e.code, e.outcome], ['no-rows', 'refused'])
    assert.match(e.message, /: a write other than a set of a whole row with no if, op, ttl or while, on a resource opened with rows: false$/)
    assert.match(e.hint, /^Publish with set\(\) of a whole row/)
    f.set([keyIn(0)], 2)
    await settle()
    assert.deepEqual([s.last().ask.numbers.number, s.last().ask.numbers.before], [2, resend ? 1 : 0], resend ? 'the logged refusal is no hole' : 'a hole')
  }
})

test('only a leader\'s no-rows names a stream: its fenced and its bad-arg of a set name no such write (stream-rows.1)', async () => {
  for (const [code, name] of [[51, 'fenced'], [7, 'bad-arg']] as const) {
    const { s, f } = await manual()
    const h = f.set([keyIn(0)], 1) as Handle<Ack>
    await settle()
    await answer(s, s.last(), { code })
    const e = await rejection(h) as FeroError
    assert.equal(e.code, name)
    assert.doesNotMatch(e.message, /rows: false/, name)
  }
})

// ---- Only the latest copy's answer counts ----

test('only the latest copy\'s answer counts (client-sessions.1)', async () => {
  const { s, f } = await manual()
  const h = f.set([keyIn(0)], 1)
  await settle()
  const first = s.last()
  s.tick(s.client.span)
  assert.deepEqual(s.got.slice(-2).map((g) => g.ask.copy), [0, 1], 'the resend span passed: copy 1 went')
  const second = s.last()
  await answer(s, first, { code: 19 })
  assert.equal(await settled(h), false, 'copy 0\'s answer is not taken')
  await answer(s, second, { version: { epoch: 0, seq: 2 } })
  assert.equal((await h).version, versionText(0, 2))
})

test('a copy answered not taken clears only itself: after it, a lost copy and a later wrong-cluster read unknown', async () => {
  const { s, res } = await manual()
  const h = s.client.write(res, [keyIn(0)], 'update', 1, undefined) as Handle<Ack>
  await settle()
  await notNow(s, s.last(), 142)
  const g1 = s.last()
  assert.equal(g1.ask.copy, 1)
  s.drop(g1.link)
  s.pump()
  await settle()
  const g2 = s.last()
  assert.equal(g2.ask.copy, 2)
  await nowhere(s, h)
  assert.deepEqual(await codeOf(h), ['wrong-cluster', 'unknown'], 'copy 1 left with no answer, so it may have been taken')
})

test('a wrong-cluster to an ask with no check, where none passed or was refused, goes again only after the not-now wait, and with the check; refused by every server, it was never taken (2.2, 2.4)', async () => {
  const { s, f } = await manual()
  const from = s.got.length
  // The leader of group 1, whose link is new: one frame, and only the first ask carries the check.
  const writes = [f.set([keyIn(1)], 1), f.set([keyIn(1, 1)], 2)]
  await settle()
  assert.deepEqual(s.got.slice(from).map((g) => g.ask.check !== null), [true, false])
  // b is told of no check at first: `retry` to that, and its word on the id alone is no verdict. Then b
  // and c refuse the check, and what rode behind it; a took one at the open.
  const asked: string[][] = []
  for (let out = s.got.slice(from); out.length > 0;) {
    asked.push(out.map((g) => `${g.address}${g.ask.check === null ? '' : ' check'}`))
    const at = s.got.length
    for (const g of out) s.reply(g, asked.length === 1 && g.ask.check !== null ? { code: 142, retryAfter: 0, check: null } : { code: 124 })
    s.flush()
    await settle()
    s.tick(NOT_NOW_MS - 1)
    await settle()
    assert.equal(s.got.length, at, 'no copy goes before the wait is over')
    s.tick(1)
    await settle()
    out = s.got.slice(at)
  }
  assert.deepEqual(asked, [['b check', 'b'], ['b check', 'b'], ['c check', 'c'], ['a', 'a']])
  for (const w of writes) assert.deepEqual(await codeOf(w as Handle<Ack>), ['wrong-cluster', 'refused'])
})

test('a hint whose check did not pass at a server leaves the check to the first write there: told wrong-cluster it goes to the next server, and told retry it goes again with the check (2.2)', async () => {
  for (const code of [124, 142]) {
    const s = new Script()
    s.auto.hints = false
    const p = open('orders', { hosts: ['a', 'b'] }, s.client)
    // The first host, the leader of group 0, refuses the open's check, and the next takes it.
    for (let i = 0; i < 10 && !(await settled(p)); i++) {
      s.pump()
      for (const g of s.got.filter((x) => !x.answered)) {
        s.reply(g, g.address === 'b' || g.ask.check?.name !== 'orders' ? {} : code === 124 ? { code } : { code, retryAfter: 100, check: null })
      }
      s.flush()
      s.tick(100)
      await settle()
    }
    const f = await p
    s.auto.writes = false
    const from = s.got.length
    const w = f.set([keyIn(0)], 1)
    await settle()
    // As crates/kernel/src/route.rs answers a check, and an id alone, of a name not open there.
    for (let i = 0; i < 20 && !(await settled(w)); i++) {
      for (const g of s.got.slice(from).filter((x) => !x.answered)) {
        s.reply(g, g.address === 'b' ? { version: { epoch: 0, seq: 1 } } : g.ask.check === null || code === 124 ? { code: 124 } : { code, retryAfter: 100, check: null })
      }
      s.flush()
      s.tick(100)
      await settle()
    }
    const copies = s.got.slice(from).filter((g) => g.ask.kind === 'write')
    assert.ok(copies.every((g) => (g.ask.check !== null) === (g.address === 'a')), `after a hint told ${code}, each copy there carries the check`)
    if (code === 124) assert.deepEqual([copies.map((g) => g.address), (await w).version], [['a', 'b'], versionText(0, 1)])
    else assert.deepEqual([copies.every((g) => g.address === 'a'), await settled(w)], [true, false], 'it waits for the app\'s open')
  }
})

test('a check answered retry did not pass, so the next copy carries it again, and a wrong-cluster to an ask with no check before one passed is not final: a write to a server whose app opens late ends done (2.2; spec/HEAL.md 2.13)', async () => {
  const { s, f } = await manual()
  const from = s.got.length
  // The leader of group 1, whose link is new.
  const [k1, k2] = [keyIn(1), keyIn(1, 1)]
  const writes = [f.set([k1], 1), f.set([k2], 2)]
  /** The server before its app's open: `retry` to an ask with the check, and to an id alone `wrong-cluster` (crates/kernel/src/route.rs). */
  const early = async (): Promise<void> => {
    for (const g of s.got.slice(from).filter((x) => !x.answered)) s.reply(g, g.ask.check === null ? { code: 124 } : { code: 142, retryAfter: 100, check: null })
    s.flush()
    await settle()
  }
  await settle()
  for (let i = 0; i < 4; i++) {
    await early()
    for (const [n, w] of writes.entries()) assert.equal(await settled(w), false, `round ${i}: write ${n + 1} waits for the app's open`)
    s.tick(100)
    await settle()
  }
  // The app opens the resource.
  for (let i = 0; i < 4 && s.client.open.length > 0; i++) {
    for (const g of s.got.slice(from).filter((x) => !x.answered)) s.reply(g, { version: { epoch: 0, seq: 1 } })
    s.flush()
    s.tick(100)
    await settle()
  }
  assert.deepEqual((await Promise.all(writes)).map((a) => a.key), [[k1], [k2]])
})
