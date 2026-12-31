// J-run's rows of a run's own asks (server/DESIGN.md 5.3; 2.9), on the rig of runs.ts: every write of
// a root call, a room's among them, and each call it makes go in a stream of the run's own
// (`stream-numbers.15`); the run's end waits for them (`writer-judging.10`); and a nested call's
// reason goes up with its code (`methods.10`). A root call's run ends when its table is lost
// (spec/DISK.md 2.6).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { ANSWERS, LEADERSHIP, WAITS } from '../items.ts'
import type { Ctx } from '../handler/ctx.ts'
import type { Own, RootEnd } from './entries.ts'
import { answer, answerItem, leadership, outcome, settle, take, waits } from './stub.ts'
import { CONFLICT, DONE, THREW, UNKNOWN } from '../../client/src/codec/code.ts'
import { FeroError } from '../../client/src/error.ts'
import { slotOfStep } from '../../client/src/codec/slot.ts'
import { versionText } from '../../client/src/codec/version.ts'
import { type Ack } from '../../client/src/handle.ts'
import { DEEP } from '../../client/src/key.ts'
import { type Answer, hasReason } from '../../client/src/codec/answer.ts'
import { P0, P1, answerOwn, brief, call, code, open, rowOfOwn, step, withMain } from './runs.ts'

/** The lens at `steps` from the root, each of its names a call. */
const at = (ctx: Ctx, ...steps: string[]): Record<string, (v: unknown, o?: unknown) => PromiseLike<unknown>> => {
  let l = ctx.data as any
  for (const s of steps) l = l[s]
  return l
}

test('a root call\'s write is an own ask in the run\'s stream, not the life\'s; the end waits for its answer, its value read then', async () => {
  await withMain(async (line, m) => {
    let w: PromiseLike<Ack> | null = null
    const h = await open(line, m, {
      spread(v: number, ctx: Ctx) {
        w = (ctx.data as Record<string, { set(v: unknown): PromiseLike<Ack> }>)[P1]!.set(v)
        const out = { ended: false }
        w.then(() => { out.ended = true }, () => { out.ended = true })
        return out
      },
    })
    void h.set([P0, 'x'], 1)
    await call(line, m, 0, 'spread', 3)
    // The handler has returned, but its own ask is open: the end waits.
    const first = step(line, m)
    assert.deepEqual([first.ends, first.own.map((o) => o.ask.kind)], [[], ['hint', 'hint']])
    await answerOwn(line, m, first.own)
    const second = step(line, m)
    assert.deepEqual(second.ends, [], 'the end still waits')
    assert.deepEqual(second.own.map(rowOfOwn).sort(), [P0, P1].sort())
    const life = second.own.find((o) => rowOfOwn(o) === P0) as Own
    const run = second.own.find((o) => rowOfOwn(o) === P1) as Own
    const session = m.client()?.session.id
    assert.equal(life.ask.numbers.stream, session, 'the life\'s own write is in its session')
    assert.notEqual(run.ask.numbers.stream, session, 'the run\'s write is in a stream of its own')
    assert.ok(run.ask.numbers.stream < 1n << 63n, 'the run stream\'s id has bit 63 clear')
    assert.equal(await outcome(w!), 'waiting')
    await answerOwn(line, m, [run])
    assert.ok(!((await outcome(w!)) instanceof Error))
    assert.deepEqual(step(line, m).ends.map(brief), [['ended', { ended: true }]], 'the end goes once its own ask has ended')
  })
})

test('the rooms\' S2: a handler\'s room.set is an own ask of a room write in the run\'s stream, and a write to one of its rows after it is the next number in the same stream and slot, so the leader takes them in the order made; the room write\'s Ack comes back with key [room] (spec/SURFACE.md 5.9, item 4)', async () => {
  DEEP.add('orders')
  try {
    await withMain(async (line, m) => {
      let w: PromiseLike<Ack> | null = null
      let u: PromiseLike<Ack> | null = null
      await open(line, m, {
        fill(_v: unknown, ctx: Ctx) {
          const room = (ctx.data as Record<string, { set(v: unknown): PromiseLike<Ack>, u9: { set(v: unknown): PromiseLike<Ack> } }>)[P1]!
          w = room.set({ u1: 1, u2: 'x' })
          u = room.u9.set(9)
          const out = { ended: false }
          Promise.all([w, u]).then(() => { out.ended = true }, () => { out.ended = true })
          return out
        },
      })
      await call(line, m, 0, 'fill', null)
      const first = step(line, m)
      assert.deepEqual(first.ends, [], 'the end waits for both')
      assert.ok(first.own.length > 0 && first.own.every((o) => o.ask.kind === 'hint'), 'the client asks for its layout first')
      await answerOwn(line, m, first.own)
      const second = step(line, m)
      assert.deepEqual(second.ends, [], 'the end still waits')
      assert.equal(second.own.length, 2)
      const [room, row] = second.own as [Own, Own]
      assert.ok(room.ask.item?.kind === 'write' && row.ask.item?.kind === 'write')
      const rw = room.ask.item.write
      assert.deepEqual([rw.room, rw.change.type, rw.change.rows, rw.change.path, rw.change.value], [true, 'update', [P1], [], { u1: 1, u2: 'x' }])
      assert.deepEqual([row.ask.item.write.room === true, row.ask.item.write.change.rows], [false, [P1, 'u9']])
      // One stream, the run's, and one slot, the room's: the row write's number follows the room
      // write's, so the leader judges it after.
      assert.notEqual(room.ask.numbers.stream, m.client()?.session.id, 'the run\'s room write is in a stream of its own')
      assert.equal(row.ask.numbers.stream, room.ask.numbers.stream)
      assert.equal(slotOfStep(P1), slotOfStep(rowOfOwn(row) as string))
      assert.equal(Number(row.ask.numbers.number), Number(room.ask.numbers.number) + 1)
      assert.equal(await outcome(w!), 'waiting')
      await answerOwn(line, m, [room, row])
      const ack = await outcome(w!) as Ack
      assert.deepEqual([ack.key, ack.version, ack.value], [[P1], versionText(0, 1 + room.ask.ask), undefined])
      assert.deepEqual((await outcome(u!) as Ack).key, [P1, 'u9'])
      assert.deepEqual(step(line, m).ends.map(brief), [['ended', { ended: true }]])
    })
  } finally {
    DEEP.delete('orders')
  }
})

test('a method call from a handler is an own ask in the run\'s stream, and its value is the handler\'s', async () => {
  await withMain(async (line, m) => {
    await open(line, m, {
      chain(v: unknown, ctx: Ctx) { return at(ctx, P0, 'n').relay!(v) },
    })
    await call(line, m, 0, 'chain', 5)
    const first = step(line, m)
    assert.deepEqual(first.ends, [], 'nothing to hand down while its call is out')
    assert.deepEqual(first.own.map((o) => o.ask.kind), ['hint', 'hint'])
    await answerOwn(line, m, first.own)
    const { ends, own } = step(line, m)
    assert.deepEqual(ends, [])
    assert.deepEqual(own.map((o) => [o.ask.kind, o.ask.call?.method, o.ask.call?.arg, o.ask.rows, o.ask.path]), [['call', 'relay', 5, [P0], ['n']]])
    assert.notEqual((own[0] as Own).ask.numbers.stream, m.client()?.session.id)
    await answerOwn(line, m, own, `orders.${P0}.n`)
    assert.deepEqual(step(line, m).ends.map(brief), [['ended', `orders.${P0}.n`]])
  })
})

test('a method call from a handler with { once } or a wrong option is refused bad-arg at issue and never sent (2.11; METHODS pick 4)', async () => {
  await withMain(async (line, m) => {
    const hints: string[] = []
    await open(line, m, {
      twice(v: unknown, ctx: Ctx) {
        const row = at(ctx, P0, 'n')
        // The same once name twice: before, both went out and the callee ran twice.
        const made = [row.relay!(v, { once: 'order-981' }), row.relay!(v, { once: 'order-981' }), at(ctx).ping!(v, { once: 'order-981' }), row.relay!(v, { retry: 'yes' })]
        return Promise.all(made.map((r) => outcome(r).then((x) => { hints.push(x instanceof FeroError ? x.hint : String(x)); return code(x) })))
      },
    })
    await call(line, m, 0, 'twice', 5)
    let own: Own[] = []
    let ends: RootEnd[] = []
    for (let i = 0; i < 3 && ends.length === 0; i++) {
      const s = step(line, m)
      own = own.concat(s.own)
      ends = s.ends
      if (s.own.length > 0) await answerOwn(line, m, s.own)
    }
    assert.deepEqual(own.filter((o) => o.ask.kind === 'call'), [], 'no call sent')
    assert.deepEqual(ends.map(brief), [['ended', ['bad-arg refused', 'bad-arg refused', 'bad-arg refused', 'bad-arg refused']]])
    assert.deepEqual(hints.map((h) => /^Leave once out of the call: it is not built yet\.$/.test(h)), [true, true, true, false])
    assert.equal(hints[3], 'Pass retry: true, or leave it out.')
  })
})

test('a method call from a handler takes timeout and retry, and goes as one own ask (METHODS pick 4)', async () => {
  await withMain(async (line, m) => {
    await open(line, m, {
      twice(v: unknown, ctx: Ctx) {
        return at(ctx, P0, 'n').relay!(v, { timeout: '5s', retry: true })
      },
    })
    await call(line, m, 0, 'twice', 5)
    let own: Own[] = []
    let ends: RootEnd[] = []
    for (let i = 0; i < 4 && ends.length === 0; i++) {
      const s = step(line, m)
      own = own.concat(s.own)
      ends = s.ends
      if (s.own.length > 0) await answerOwn(line, m, s.own, 'back')
    }
    assert.equal(own.filter((o) => o.ask.kind === 'call').length, 1, 'one call sent')
    assert.deepEqual(ends.map(brief), [['ended', 'back']])
  })
})

test('P3 a run\'s end names where its own asks wrote, each slot once at its last version; none where one may have written more than its answer says, or past 16 slots; nothing where none wrote, and nothing on a refusal (spec/METHODS.md pick 20)', async () => {
  const slot = slotOfStep(P1)
  const at = (seq: number) => ({ epoch: 0, seq })
  /** Seventeen rows of the other group, each in a slot of its own, by their slots. */
  const many = new Map<number, string>()
  for (let k = 0; many.size < 17; k++) if (slotOfStep(`q${k}`) >= 2048) many.set(slotOfStep(`q${k}`), `q${k}`)
  const slots = [...many.keys()].sort((a, b) => a - b)
  interface Row { set(v: unknown): PromiseLike<Ack>, inner(): PromiseLike<unknown> }
  /** What the end says, once each own ask that `go` made is answered as `said` gives, in the order made. */
  const end = async (go: (root: Record<string, Row>) => unknown, said: Partial<Answer>[]): Promise<RootEnd> => {
    let got: RootEnd | undefined
    await withMain(async (line, m) => {
      await open(line, m, { go: (_v: unknown, ctx: Ctx) => go(ctx.data as Record<string, Row>) })
      await call(line, m, 0, 'go', null)
      for (let turn = 0; got === undefined && turn < 9; turn++) {
        const { ends, own } = step(line, m)
        got = ends[0]
        const hints = own.filter((o) => o.ask.kind === 'hint')
        await answerOwn(line, m, hints)
        line.takes.push(take(...own.filter((o) => o.ask.kind !== 'hint').map((o): [number, Uint8Array] => {
          const { code: c = DONE, ...more } = said.shift() ?? {}
          return [ANSWERS, answerItem(0, answer(o.ask.ask, c, { ...hasReason(c) ? { reason: 'r' } : {}, ...more }))]
        })))
        m.turn()
        await settle()
      }
    })
    assert.ok(got !== undefined, 'the run ended')
    assert.deepEqual(said, [], 'each answer was used')
    return got
  }
  const [low, high] = [slots[0] as number, slots[16] as number]
  const inner = (root: Record<string, Row>): PromiseLike<unknown> => (root[P1] as Row).inner()
  const said = async (go: (root: Record<string, Row>) => unknown, ...answers: Partial<Answer>[]): Promise<unknown> => (await end(go, answers)).places

  // Two writes of one row, and a nested call that names that slot and two more.
  assert.deepEqual(await said(async (root) => { await (root[P1] as Row).set(1); await inner(root); await (root[P1] as Row).set(2) },
    { version: at(4) }, { places: [{ slot: low, at: at(1) }, { slot, at: at(7) }, { slot: high, at: at(3) }].sort((a, b) => a.slot - b.slot) }, { version: at(5) }),
  [{ slot: low, at: at(1) }, { slot, at: at(7) }, { slot: high, at: at(3) }].sort((a, b) => a.slot - b.slot))
  // None wrote: a call that only read, a write refused, and no own ask at all.
  assert.equal(await said(inner, {}), null)
  assert.equal(await said((root) => (root[P1] as Row).set(1).then(null, () => null), { code: CONFLICT, current: at(9) }), null)
  assert.equal(await said(() => null), null)
  // More than the answers say: a call that wrote more, one that threw, one lost; and a write kept no more.
  assert.deepEqual(await said(async (root) => { await (root[P1] as Row).set(1); await inner(root) }, { version: at(4) }, { places: [] }), [])
  assert.deepEqual(await said((root) => inner(root).then(null, () => null), { code: THREW }), [])
  assert.deepEqual(await said((root) => inner(root).then(null, () => null), { code: UNKNOWN }), [])
  assert.deepEqual(await said((root) => (root[P1] as Row).set(1).then(() => null), { skipped: true }), [])
  // Sixteen slots are named, seventeen are not.
  const each = (n: number) => (root: Record<string, Row>): void => { for (const s of slots.slice(0, n)) void (root[many.get(s) as string] as Row).set(1) }
  const done = (n: number): Partial<Answer>[] => Array.from({ length: n }, () => ({ version: at(1) }))
  assert.deepEqual(await said(each(16), ...done(16)), slots.slice(0, 16).map((s) => ({ slot: s, at: at(1) })))
  assert.deepEqual(await said(each(17), ...done(17)), [])
  // A handler that throws after a write: the refusal names none.
  const threw = await end(async (root) => { await (root[P1] as Row).set(1); throw new Error('no') }, [{ version: at(4) }])
  assert.deepEqual([threw.outcome.kind, threw.places], ['refused', null])
})

test('a nested call the handler fires and does not await holds the run\'s end until it has ended (writer-judging.10)', async () => {
  await withMain(async (line, m) => {
    await open(line, m, {
      fire(v: unknown, ctx: Ctx) {
        void at(ctx, P0, 'n').relay!(v)
        return 'done'
      },
    })
    await call(line, m, 0, 'fire', 5)
    const first = step(line, m)
    assert.deepEqual(first.ends, [], 'the handler has returned, but its call is out: no end yet')
    await answerOwn(line, m, first.own)
    const { ends, own } = step(line, m)
    assert.deepEqual(ends, [], 'still no end while the call is open')
    assert.deepEqual(own.map((o) => o.ask.kind), ['call'])
    await answerOwn(line, m, own, 'x')
    assert.deepEqual(step(line, m).ends.map(brief), [['ended', 'done']], 'the end goes once the call has ended')
  })
})

test('one stream a run, for rows of both groups; no loss of a group ends it, and its end is of group "none"', async () => {
  await withMain(async (line, m) => {
    const seen: string[] = []
    const ws: PromiseLike<Ack>[] = []
    await open(line, m, {
      fan(v: number, ctx: Ctx) {
        seen.push(String(ctx.at), String(ctx.data))
        const root = ctx.data as Record<string, { set(v: unknown): PromiseLike<Ack> }>
        ws.push((root[P0] as { set(v: unknown): PromiseLike<Ack> }).set(v), (root[P1] as { set(v: unknown): PromiseLike<Ack> }).set(v))
        return v * 2
      },
    })
    await call(line, m, 2, 'fan', 4)
    assert.deepEqual(seen, ['orders', 'orders'], 'ctx.at is the root')
    const first = step(line, m)
    assert.deepEqual(first.ends, [], 'a root call hands down no write')
    assert.deepEqual(first.own.map((o) => o.ask.kind), ['hint', 'hint'])
    await answerOwn(line, m, first.own)
    const { ends, own } = step(line, m)
    assert.deepEqual(ends, [])
    assert.deepEqual(own.map(rowOfOwn), [P0, P1])
    const stream = (own[0] as Own).ask.numbers.stream
    assert.equal((own[1] as Own).ask.numbers.stream, stream, 'one stream a run')
    assert.notEqual(stream, m.client()?.session.id)
    // A loss of a group ends no root call's run.
    line.takes.push(take([LEADERSHIP, leadership(0, false, 1)]))
    m.turn()
    assert.equal(await outcome(ws[0]!), 'waiting')
    await answerOwn(line, m, own)
    const ended = step(line, m).ends
    assert.deepEqual(ended.map(brief), [['ended', 8]])
    const e = ended[0] as RootEnd
    assert.deepEqual([e.link, e.ask], [9, 2], 'the call\'s link and ask')
    // Another root call: a stream of its own.
    await call(line, m, 3, 'fan', 1)
    const next = step(line, m).own
    assert.deepEqual(next.map(rowOfOwn), [P0, P1])
    assert.notEqual((next[0] as Own).ask.numbers.stream, stream, 'each run its own stream')
  })
})

test('a root call\'s run ends when its table is another server\'s (kind 15): Node has answered it, what it asked ends, and no end goes down', async () => {
  await withMain(async (line, m) => {
    let signal: AbortSignal | null = null
    let w: PromiseLike<Ack> | null = null
    await open(line, m, {
      async fan(v: number, ctx: Ctx) {
        signal = ctx.signal
        await (w = (ctx.data as Record<string, { set(v: unknown): PromiseLike<Ack> }>)[P0]!.set(v))
        return v
      },
    })
    await call(line, m, 2, 'fan', 4)
    await answerOwn(line, m, step(line, m).own)
    assert.deepEqual(step(line, m).own.map(rowOfOwn), [P0])
    line.takes.push(take([WAITS, waits(2, 1)]))
    m.turn()
    assert.deepEqual([signal!.aborted, await outcome(w!)], [false, 'waiting'], 'another table')
    line.takes.push(take([WAITS, waits(1, 1)]))
    m.turn()
    assert.equal(signal!.aborted, true)
    const e = await outcome(w!)
    assert.ok(e instanceof FeroError, String(e))
    assert.deepEqual([e.code, e.outcome], ['unknown', 'unknown'], 'it left, and is not written later')
    assert.deepEqual(step(line, m), { ends: [], own: [] })
  })
})

/**
 * Node's answer to the caller of a run that ended as `h` did (2.9, "In Node", item 7, kept by
 * V5-61): the end's value, or its code with its reason as field 9 only where the code has that
 * field (`rule`, `invalid`, `schema`, `threw`), a text else an empty text.
 */
const answerOf = (ask: number, h: RootEnd): Answer => {
  const o = h.outcome
  if (o.kind === 'ended') return answer(ask, DONE, { result: { value: o.value } })
  return answer(ask, o.code, hasReason(o.code) ? { reason: typeof o.reason === 'string' ? o.reason : '' } : {})
}

/**
 * `chain` awaits a nested `relay`, which awaits a nested `stamp`, each a run on this one line: the
 * test plays Node between them, taking each own call up as a kind 2 and answering it from its
 * callee's end as `answerOf` does. `stampAnswer` answers `relay`'s call of `stamp` in place of
 * `stamp`'s own end, when given. Gives each run's end, `stamp`'s (or null), `relay`'s, `chain`'s.
 */
const nested = async (stamp: (v: unknown, ctx: Ctx) => unknown, stampAnswer: ((ask: number) => Answer) | null): Promise<(RootEnd | null)[]> => {
  let ends: (RootEnd | null)[] = []
  await withMain(async (line, m) => {
    await open(line, m, {
      chain: async (v: unknown, ctx: Ctx) => await at(ctx, P0).relay!(v),
      relay: async (v: unknown, ctx: Ctx) => await at(ctx, P0).stamp!(v),
      stamp,
    })
    const one = (s: { ends: RootEnd[] }): RootEnd => {
      assert.equal(s.ends.length, 1, 'one end in the step')
      return s.ends[0] as RootEnd
    }
    const callOf = (s: { own: Own[] }, method: string): Own => {
      const o = s.own.find((x) => x.ask.kind === 'call')
      assert.equal(o?.ask.call?.method, method, `an own call of ${method}`)
      return o as Own
    }
    await call(line, m, 0, 'chain', 5)
    await answerOwn(line, m, step(line, m).own)
    const relayCall = callOf(step(line, m), 'relay')
    await call(line, m, 1, 'relay', 5)
    const stampCall = callOf(step(line, m), 'stamp')
    let stampEnd: RootEnd | null = null
    let toRelay: Answer
    if (stampAnswer === null) {
      await call(line, m, 2, 'stamp', 5)
      stampEnd = one(step(line, m))
      toRelay = answerOf(stampCall.ask.ask, stampEnd)
    } else toRelay = stampAnswer(stampCall.ask.ask)
    line.takes.push(take([ANSWERS, answerItem(0, toRelay)]))
    m.turn()
    await settle()
    const relayEnd = one(step(line, m))
    line.takes.push(take([ANSWERS, answerItem(0, answerOf(relayCall.ask.ask, relayEnd))]))
    m.turn()
    await settle()
    ends = [stampEnd, relayEnd, one(step(line, m))]
  })
  return ends
}

/** A run's end, short: its outcome's code and reason. */
const endOf = (h: RootEnd | null): unknown => (h === null ? null : h.outcome.kind === 'refused' ? [h.outcome.code, h.outcome.reason] : h.outcome)

test('a handler that lets a nested call\'s refusal through ends with the callee\'s reason, two levels up; a code with no reason on the wire carries none (methods.10)', async () => {
  // `stamp` throws `odd`: `threw` carries its reason on the wire, so `relay` and `chain` end with it.
  assert.deepEqual((await nested(() => { throw new Error('odd') }, null)).map(endOf), [[56, 'odd'], [56, 'odd'], [56, 'odd']])
  // `relay`'s `stamp` answered `unknown`, which carries no reason: `relay` ends `threw` with that
  // error's message (V5-55), and `chain` with `relay`'s reason, which `threw` carries.
  const lost = (await nested(() => 'never run', (ask) => answer(ask, UNKNOWN))).map(endOf)
  assert.equal(lost[0], null)
  assert.match(String((lost[1] as unknown[])[1]), /^fero: unknown \(unknown\)/)
  assert.deepEqual(lost[2], lost[1], 'chain ends with relay\'s reason')
  // `stamp` lets its write's `bad-arg` through: the code reaches each caller as itself, but its
  // reason has no field on the wire, so no caller learns it (an open point: server/DESIGN.md 7.2).
  const bad = (await nested(async (_v: unknown, ctx: Ctx) => await at(ctx, P0).set!(1, { from: {} }), null)).map(endOf)
  assert.deepEqual(bad[0], [7, 'fero: bad-arg (refused): a from in a handler'])
  assert.deepEqual(bad.slice(1), [[7, 'fero: bad-arg (refused)'], [7, 'fero: bad-arg (refused)']], 'the code as itself; its words lost at the wire')
})

test('a handler that lets a nested call\'s rule, invalid or schema refusal through ends with that code and its reason (methods.10)', async () => {
  // These codes are the run's own: the reason goes up as the error holds it, not as its message.
  for (const code of [52, 19, 18]) {
    const ends = (await nested(() => 'never run', (ask) => answer(ask, code, { reason: 'no good' }))).map(endOf)
    assert.deepEqual(ends.slice(1), [[code, 'no good'], [code, 'no good']], `code ${code}`)
  }
})

test('a handler that lets a nested call\'s empty reason through keeps it empty one level up (methods.10)', async () => {
  const ends = (await nested(() => { throw new Error('') }, null)).map(endOf)
  assert.deepEqual(ends, [[56, ''], [56, ''], [56, '']])
})
