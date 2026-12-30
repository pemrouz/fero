// J-backing (server/DESIGN.md 5.3; 2.8): the seam to `data` 5's backing on a scripted line. A
// small row store here answers call 6 and makes each take's kind 7 and kind 8 items as SHAPES
// 10.1, 10.3 and 10.6 draw them, and the rows check what `data` makes of them: each RowBacking
// call is one call 6 form or call 7, a listened take is one commit over both groups, a lean one
// is never told, every begin ends in end or abort, and `data`'s keys are text (`data-backing.5`)
// and its listening reaches call 7 (`data-backing.3`). It also holds that a row read twice is two
// objects (`fold-all.6`) and that a `connect()` makes no call 3 (`hold.1`).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { node, value, type RowNumber, type Teller } from 'data'
import { Backing, lifeData, type Data, type ResLine, type ToldItem } from '../backing.ts'
import { Main, useMain } from '../main.ts'
import { AGAIN, CALL, LEADERSHIP, NOTICES, OPENED, readItems } from '../items.ts'
import { fero, type ServerOpened } from '../open.ts'
import type { FieldList, ReadQuery } from '../line.ts'
import { aroundMain, ID, callItem, leadership, opened, scripted, settle, take, type Script } from './stub.ts'
import { Reader, Writer } from '../../client/src/codec/num.ts'
import { type Step, putSteps, readSteps } from '../../client/src/codec/change.ts'
import { putPosition } from '../../client/src/codec/version.ts'
import { putValue } from '../../client/src/codec/value.ts'
import { slotOfText } from '../../client/src/codec/slot.ts'

/** A remove, in a take's changes. */
const OUT = Symbol('remove')

interface Place { readonly key: readonly Step[], readonly group: number, there: boolean, value: unknown, seq: number }

/** How a take is told: kind 7 listened or lean, one notice a row; kind 7 listened a notice a change, as before 5.15; or kind 8. */
type How = 'listened' | 'lean' | 'records' | 'again'

/**
 * A row store as the kernel keeps one resource's: places numbered per group (group 1's from
 * 1,024, as a region's own chunk), each with its key for good; reads as of the last take, which
 * here is the state, since a take applies its changes.
 */
class Rows {
  readonly places = new Map<number, Place>()
  readonly #byKey = new Map<string, number>()
  readonly #next: number[]
  #seq = 0
  /** Each group's first place number: group 1's from 1,024 unless a row names another. */
  constructor(next: readonly [number, number] = [0, 1024]) {
    this.#next = [...next]
  }
  /** Rows per pass call: a pass goes on from its cursor. */
  perPass = 2

  #place(key: readonly Step[]): number {
    const k = JSON.stringify(key)
    const had = this.#byKey.get(k)
    if (had !== undefined) return had
    const group = typeof key[0] === 'string' && slotOfText(key[0]) >= 2048 ? 1 : 0
    const n = this.#next[group] as number
    this.#next[group] = n + 1
    this.places.set(n, { key, group, there: false, value: undefined, seq: 0 })
    this.#byKey.set(k, n)
    return n
  }

  /** Puts a row with no take: as if it were there before the backing's first read. */
  put(key: string | readonly Step[], v: unknown): number {
    const n = this.#place(typeof key === 'string' ? [key] : key)
    const p = this.places.get(n) as Place
    p.there = true
    p.value = v
    p.seq = ++this.#seq
    return n
  }

  #row(w: Writer, p: Place): void {
    putPosition(w, 0, p.seq)
    putValue(w, p.value)
  }

  /** Call 6's answer, in SHAPES 10.1's bytes. */
  answer(q: ReadQuery): Uint8Array {
    const w = new Writer(256)
    switch (q.form) {
      case 'count': w.varint([...this.places.values()].filter((p) => p.there).length); break
      case 'key':
        for (const k of q.keys) {
          const n = this.#byKey.get(JSON.stringify(readSteps(new Reader(k))))
          const p = n === undefined ? undefined : this.places.get(n)
          if (n === undefined || p === undefined || !p.there) { w.u8(0); continue }
          w.u8(1)
          w.varint(n)
          this.#row(w, p)
        }
        break
      case 'number':
        for (const n of q.numbers) {
          const p = this.places.get(n)
          if (p === undefined) { w.varint(0); continue }
          putSteps(w, p.key)
          if (!p.there) { w.u8(0); continue }
          w.u8(1)
          this.#row(w, p)
        }
        break
      case 'pass': {
        const order = [...this.places.keys()].sort((a, b) => a - b)
        const from = order.findIndex((n) => n >= q.cursor)
        let gave = 0
        let k = from < 0 ? order.length : from
        for (; k < order.length && gave < this.perPass; k++) {
          const n = order[k] as number
          const p = this.places.get(n) as Place
          if (!p.there) continue
          w.u8(1)
          putSteps(w, p.key)
          w.varint(n)
          this.#row(w, p)
          gave++
        }
        w.u8(0)
        w.varint(k < order.length ? order[k] as number : 0)
        break
      }
      case 'marks': throw new Error('no marks here')
    }
    return w.copy()
  }

  /**
   * One take: applies each change in order and gives its items, as the kernel gives them: per
   * group, kind 8 (`again`) with each row named once in number order and its row as the last
   * take left it, or kind 7, listened (fields 4 and 5) or lean, one notice a row (spec/SURFACE.md
   * 5.15): in the order of each row's first change, with its last change's version and type, bit
   * 3 only if every change left the row as it was, bit 5 for a row there before and not now, and
   * none for a row neither there before nor now; while listened, bit 2, the row now (unless bit 3
   * or 5) and the row before on each. `records` is a listened take told a notice a change, as the
   * kernel did before 5.15, which `data` folds the same.
   */
  take(changes: readonly (readonly [string, unknown])[], how: How): Uint8Array {
    return take(...this.items(changes, how))
  }

  /** One take's items, as `take` gives them. */
  items(changes: readonly (readonly [string, unknown])[], how: How): [number, Uint8Array][] {
    const before = new Map<number, { there: boolean, value: unknown, seq: number }>()
    /** Each row's notice so far, in the order of its first change: its last type, and whether every change left it as it was. */
    const told = new Map<number, { out: boolean, same: boolean }>()
    const notices: Writer[] = [new Writer(64), new Writer(64)]
    for (const [key, v] of changes) {
      const n = this.#place([key])
      const p = this.places.get(n) as Place
      const first = !before.has(n)
      if (first) before.set(n, { there: p.there, value: p.value, seq: p.seq })
      if (v === OUT && !p.there) continue
      const was = { there: p.there, value: p.value }
      const out = v === OUT
      const same = !out && p.there && Object.is(p.value, v)
      p.there = !out
      p.value = out ? undefined : v
      p.seq = ++this.#seq
      const had = told.get(n)
      told.set(n, { out, same: (had?.same ?? true) && same })
      if (how !== 'records') continue
      const w = notices[p.group] as Writer
      w.u8((out ? 2 : 0) | (first ? 4 : 0) | (same ? 8 : 0) | (out ? 32 : 0))
      w.varint(n)
      putPosition(w, 0, p.seq)
      if (!same && !out) putValue(w, p.value)
      if (first) {
        if (was.there) putValue(w, was.value)
        else w.u8(0)
      }
    }
    if (how === 'listened' || how === 'lean') {
      for (const [n, { out, same }] of told) {
        const p = this.places.get(n) as Place
        const b = before.get(n) as { there: boolean, value: unknown, seq: number }
        if (!b.there && !p.there) continue
        const listened = how === 'listened'
        const w = notices[p.group] as Writer
        w.u8((out ? 2 : 0) | (listened ? 4 : 0) | (same ? 8 : 0) | (b.there && !p.there ? 32 : 0))
        w.varint(n)
        putPosition(w, 0, p.seq)
        if (!listened) continue
        if (!same && p.there) putValue(w, p.value)
        if (b.there) putValue(w, b.value)
        else w.u8(0)
      }
    }
    const items: [number, Uint8Array][] = []
    for (const g of [0, 1]) {
      const body = new Writer(64)
      body.raw(ID)
      body.u16(g)
      if (how === 'again') {
        const rows = [...before.keys()].filter((n) => (this.places.get(n) as Place).group === g).sort((a, b) => a - b)
        if (rows.length === 0) continue
        for (const n of rows) {
          const b = before.get(n) as { there: boolean, value: unknown, seq: number }
          body.varint(n)
          if (!b.there) { body.u8(0); continue }
          body.u8(1)
          putPosition(body, 0, b.seq)
          putValue(body, b.value)
        }
        items.push([AGAIN, body.copy()])
      } else {
        const w = notices[g] as Writer
        if (w.n === 0) continue
        body.raw(w.bytes())
        items.push([NOTICES, body.copy()])
      }
    }
    return items
  }
}

/** A world, a scripted line answering call 6 from `rows`, and a main thread with a maker of backed sources. */
const withData = async (fn: (o: { line: Script, m: Main, rows: Rows, lines: string[] }) => Promise<void> | void): Promise<void> => {
  const lines: string[] = []
  const print = (where: string, e: unknown): void => { lines.push(`${where}: ${e instanceof Error ? e.message : String(e)}`) }
  await aroundMain({ print, data: lifeData() }, async (line, m) => {
    const rows = new Rows()
    line.answer = (_res, q) => rows.answer(q)
    await fn({ line, m, rows, lines })
  })
}

/** Opens `orders` (number 1) on `m`, its kind 10 taken. */
const open = (line: Script, m: Main): void => {
  void m.open('orders')
  line.takes.push(take([OPENED, opened(1)]))
  m.turn()
}

/** Each set the mirror got, once a commit: `connect(obj, prop)` sets the prop at the attach and at each commit. */
const mirror = (): { sets: unknown[], obj: Record<string, unknown> } => {
  const sets: unknown[] = []
  const obj = {}
  Object.defineProperty(obj, 'v', { set: (x: unknown) => { sets.push(JSON.parse(JSON.stringify(x))) }, enumerable: true })
  return { sets, obj }
}

/** A ResLine that records its calls and answers from `rows`. */
const io = (rows: Rows, calls: unknown[] = []): ResLine => ({
  read: (q, buf) => {
    calls.push(q)
    const b = rows.answer(q)
    if (b.length > buf.length) return 0
    buf.set(b)
    return b.length
  },
  listen: (on, fields) => { calls.push({ on, fields }) },
})

const fieldText = (f: FieldList | null): string[] | null => f === null ? null : f.map((p) => readSteps(new Reader(p)).join('.'))

test('the bind makes no line call; data needs an open resource and the shell\'s maker', async () => {
  await withData(({ line, m }) => {
    assert.throws(() => m.data('orders'), /has not opened/)
    open(line, m)
    line.calls.length = 0
    const d = m.data('orders')
    assert.equal(m.data('orders'), d, 'one source a name in a life')
    assert.deepEqual(line.calls, [], 'backed() calls bind alone')
  })
  const { line, done } = scripted()
  try {
    const m = new Main({ founding: { voters: 3 }, print: () => {} })
    open(line, m)
    assert.throws(() => m.data('orders'), /no `data` in this process/)
    m.system('#sessions')
    line.takes.push(take([OPENED, opened(2)]))
    m.turn()
    assert.throws(() => m.data('#sessions'), /a system resource/)
  } finally {
    done()
  }
})

test('each RowBacking call is one call 6 form, as of the last take; a read past its room is made again in twice the room', () => {
  const rows = new Rows()
  const calls: unknown[] = []
  const a = rows.put('a', 5)
  const b = rows.put('p3', { n: 1 })
  const big = 'x'.repeat(100_000)
  rows.put('big', big)
  rows.put('p0', 9)
  const k = new Backing('orders', io(rows, calls))
  assert.equal(k.size(), 4)
  const out = { num: 0, key: '', ver: 0, buf: new Uint8Array(0), at: 0, len: 0 } as unknown as Parameters<Backing['find']>[1]
  assert.equal(k.find('p3', out), true)
  assert.equal(out.num, b)
  assert.equal(out.ver, 2)
  assert.deepEqual([...out.buf.subarray(out.at, out.at + out.len)], [8, 1, 1, 0x6e, 5, 2])
  assert.equal(k.find('nope', out), false)
  assert.equal(k.numOf('a'), a)
  assert.equal(k.numOf('nope'), -1)
  assert.equal(k.read(a as never, out), true)
  assert.equal(out.key, 'a')
  assert.equal(k.read(999 as never, out), false)
  assert.equal(k.keyOf(b as never), 'p3')
  assert.equal(k.keyOf(999 as never), undefined)
  // The big row: 64 KiB do not hold it, so the read goes again into 128 KiB.
  const before = calls.length
  assert.equal(k.find('big', out), true)
  assert.equal(out.len, 100_000 + 4)
  assert.equal(calls.length - before, 2)
  // A pass goes on from each cursor until 0, every row once.
  const seen: string[] = []
  calls.length = 0
  k.pass(out, () => { seen.push(`${out.key}:${out.num}`) })
  assert.deepEqual(seen.sort(), [`a:${a}`, 'big:' + String(rows.put('big', big)), `p0:${rows.put('p0', 9)}`, `p3:${b}`].sort())
  assert.ok(calls.length >= 2)
  assert.deepEqual(calls.map((q) => (q as ReadQuery).form), calls.map(() => 'pass'))
  assert.equal((calls[0] as { cursor: number }).cursor, 0)
  assert.deepEqual(calls.map((q) => (q as { partition: unknown }).partition), calls.map(() => null), 'the whole resource')
  // A key removed keeps its place and key: keyOf answers, read gives no row (B6).
  const p = rows.places.get(a) as Place
  p.there = false
  assert.equal(k.keyOf(a as never), 'a')
  assert.equal(k.read(a as never, out), false)
})

test('a key not of one text step throws, which breaks the source (row 9)', () => {
  const rows = new Rows()
  const n = rows.put([7], 1)
  const m = rows.put(['a', 'b'], 1)
  const k = new Backing('orders', io(rows))
  assert.throws(() => k.keyOf(n as never), /not one text step/)
  assert.throws(() => k.keyOf(m as never), /not one text step/)
})

test('listen is call 7 at once: fields as one-step paths, [] and null the whole row, off with none (data-backing.3)', () => {
  const calls: unknown[] = []
  const k = new Backing('orders', io(new Rows(), calls))
  k.listen(true, ['a', 'b'])
  k.listen(true, [])
  k.listen(true, null)
  k.listen(false, null)
  assert.deepEqual(calls.map((c) => { const x = c as { on: boolean, fields: FieldList | null }; return [x.on, fieldText(x.fields)] }), [[true, ['a', 'b']], [true, null], [true, null], [false, null]])
})

for (const how of ['listened', 'records'] as const) {
  test(`a listened take is told as one commit over both groups: bit 2 and field 5, a remove and a row left as it was (${how === 'listened' ? 'one notice a row, as the kernel tells it' : 'two notices of one row, which data folds the same'})`, async () => {
    await withData(({ line, m, rows }) => {
      rows.put('p0', 1)
      rows.put('p1', 2)
      rows.put('p2', 3)
      open(line, m)
      const d = m.data('orders')
      const { sets, obj } = mirror()
      d.connect(obj, 'v')
      assert.deepEqual(sets, [{ p0: 1, p1: 2, p2: 3 }])
      const listens = line.calls.filter((c) => c.call === 'listen')
      assert.deepEqual(listens, [{ call: 'listen', res: 1, on: true, fields: null }])
      // p0, p1 and p2 in group 1, p3 in group 0 (by their slots): both groups' items in one take.
      assert.deepEqual(['p0', 'p1', 'p2', 'p3'].map((k) => slotOfText(k) >= 2048 ? 1 : 0), [1, 1, 1, 0])
      const changes: [string, unknown][] = [['p0', 10], ['p2', OUT], ['p1', 2], ['p3', 4], ['p0', 11]]
      const taken = rows.take(changes, how)
      const { k, log } = withTeller({ notice: ((flags: number, num: number) => { log.push(`${flags} ${num}`) }) as never })
      const t = told(taken)
      k.tell(t.bytes, t.items)
      // Group 0's p3 (0), then group 1's p0 (1,024), p2 (1,026) and p1 (1,025): p0 once or twice.
      assert.deepEqual(log.filter((l) => l !== 'begin' && l !== 'end'), how === 'listened' ? ['4 0', '4 1024', '38 1026', '12 1025'] : ['4 0', '4 1024', '38 1026', '12 1025', '0 1024'])
      line.takes.push(taken)
      m.turn()
      assert.equal(m.told, 1)
      assert.deepEqual(sets, [{ p0: 1, p1: 2, p2: 3 }, { p0: 11, p1: 2, p3: 4 }], 'one commit')
      assert.deepEqual(Object.keys(d[value] as object), ['p0', 'p1', 'p3'], 'text key order')
    })
  })
}

test('a row number of 2^32 - 3, the most the line carries under `group`, is read whole by the turn, the backing and data (SHELL 2.15 row 2)', async () => {
  // Under a thread a group, group 1's place 2^31 - 2 goes up the line as 2p + 1.
  const top = 2 ** 32 - 3
  const rows = new Rows([0, top])
  await withData(({ line, m }) => {
    line.answer = (_res, q) => rows.answer(q)
    assert.equal(rows.put('p0', 1), top, 'p0 is in group 1')
    open(line, m)
    const d = m.data('orders')
    const { sets, obj } = mirror()
    d.connect(obj, 'v')
    assert.deepEqual(sets, [{ p0: 1 }])
    const items = rows.items([['p0', 10]], 'listened')
    const taken = take(...items)
    const notices = readItems(taken, taken.length).find((i) => i.kind === NOTICES)
    assert.ok(notices !== undefined && notices.kind === NOTICES)
    const r = new Reader(notices.notices)
    r.u8()
    assert.equal(r.varint(), top, 'the notice names the row by its whole number')
    line.takes.push(take(...items))
    m.turn()
    assert.deepEqual(sets, [{ p0: 1 }, { p0: 10 }], 'data took the row by its whole number')
    const k = new Backing('orders', io(rows))
    assert.equal(k.numOf('p0'), top)
    assert.equal(k.keyOf(top as RowNumber), 'p0')
  })
})

test('a take after listening came on is read-again items: told as agains, each row read again', async () => {
  await withData(({ line, m, rows }) => {
    rows.put('p0', 1)
    open(line, m)
    const d = m.data('orders')
    const sum = d.map((v) => v as number).sum()
    assert.equal(sum[value], 1)
    line.takes.push(rows.take([['p0', 5], ['p3', 7], ['p2', 1], ['p2', OUT]], 'again'))
    line.calls.length = 0
    m.turn()
    assert.equal(m.told, 1)
    assert.equal(sum[value], 12)
    assert.ok(line.calls.some((c) => c.call === 'read' && c.q.form === 'number'), 'a row named again is read by number')
  })
})

test('a lean take while data listens is not told; a take while nothing listens is not read', async () => {
  await withData(({ line, m, rows }) => {
    rows.put('p0', 1)
    open(line, m)
    const d = m.data('orders')
    // Nothing listens yet: a take whose notices do not read is passed over unread.
    line.takes.push(take([NOTICES, Uint8Array.from([...ID, 0, 0, 0xff])]))
    m.turn()
    assert.equal(m.told, 0)
    const { sets, obj } = mirror()
    d.connect(obj, 'v')
    line.calls.length = 0
    line.takes.push(rows.take([['p0', 2]], 'lean'))
    m.turn()
    assert.equal(m.told, 0)
    assert.deepEqual(line.names(), ['take'], 'no read: the lean take is never told')
    assert.deepEqual(sets, [{ p0: 1 }])
  })
})

test('a take split over two calls 2 is told once, from a copy', async () => {
  await withData(({ line, m, rows }) => {
    rows.put('p0', 1)
    rows.put('p3', 1)
    open(line, m)
    const d = m.data('orders')
    const { sets, obj } = mirror()
    d.connect(obj, 'v')
    const both = rows.take([['p0', 2], ['p3', 3]], 'listened')
    // The two items, one a call 2: group 1's (p0), then group 0's (p3), each 5 bytes of head and its body.
    const r = new Reader(both)
    r.u8()
    const first = 5 + r.u32()
    line.takes.push(both.slice(0, first), both.slice(first))
    m.turn()
    assert.equal(m.told, 1)
    assert.deepEqual(sets, [{ p0: 1, p3: 1 }, { p0: 2, p3: 3 }])
  })
})

test('a take split over three calls 2 is told once, the middle call\'s notices as they were', async () => {
  await withData(({ line, m, rows }) => {
    for (const k of ['p0', 'p1', 'p2']) rows.put(k, 1)
    open(line, m)
    const { sets, obj } = mirror()
    m.data('orders').connect(obj, 'v')
    // Each call 2 fills the same room, so the third lies over the bytes of the second.
    line.takes.push(rows.take([['p0', 2]], 'listened'), rows.take([['p1', 'three']], 'listened'), rows.take([['p2', 4]], 'listened'))
    m.turn()
    assert.equal(m.told, 1)
    assert.deepEqual(sets, [{ p0: 1, p1: 1, p2: 1 }, { p0: 2, p1: 'three', p2: 4 }])
  })
})

test('a sink that stops the server as a take is told: no call of that take starts a handler after the stop', async () => {
  await withData(async ({ line, m, rows }) => {
    rows.put('p0', 1)
    let ran = 0
    void fero('orders', { server: true, methods: { go: { at: 'row', run() { ran++ } } } })
    line.takes.push(take([LEADERSHIP, leadership(0, true, 1)], [LEADERSHIP, leadership(1, true, 1)], [OPENED, opened(1)]))
    m.turn()
    await settle()
    let n = 0
    m.data('orders').connect(() => { if (n++ > 0) m.end() })
    const told = rows.take([['p0', 2]], 'listened')
    const call = take([CALL, callItem(9, 1, 'go', null, ['p0'])])
    const both = new Uint8Array(told.length + call.length)
    both.set(told)
    both.set(call, told.length)
    line.takes.push(both)
    m.turn()
    assert.equal(m.ended, true)
    assert.equal(ran, 0)
  })
})

test('an item that does not read throws before begin; a notice data refuses aborts the take, and the source stays broken', async () => {
  await withData(({ line, m, rows }) => {
    rows.put('p0', 1)
    open(line, m)
    const d = m.data('orders')
    d.connect({}, 'v')
    const good = rows.take([['p0', 2]], 'listened')
    line.takes.push(good.subarray(0, good.length - 1))
    assert.throws(() => m.turn(), /PastEnd|past the take's end|does not read/)
    line.takes.length = 0
    assert.doesNotThrow(() => d[value], 'nothing was told: the source is whole')
    // A listened take whose row's first notice has no row before: data refuses it (B4).
    const w = new Writer(32)
    w.raw(ID); w.u16(1)
    w.u8(4); w.varint(0); putPosition(w, 0, 9); putValue(w, 3); putValue(w, 1)
    w.u8(0); w.varint(0); putPosition(w, 0, 10); putValue(w, 4)
    w.u8(0); w.varint(5); putPosition(w, 0, 11); putValue(w, 5)
    line.takes.push(take([NOTICES, w.copy()]))
    assert.throws(() => m.turn())
    assert.throws(() => d[value], /broken/)
  })
})

test('a sink\'s throw in a take\'s commit is one fault line; a source that broke in the commit goes up', async () => {
  await withData(({ line, m, rows, lines }) => {
    rows.put('p0', 1)
    open(line, m)
    const d = m.data('orders')
    let n = 0
    d.connect(() => { if (n++ > 0) throw new Error('a sink throws') })
    line.takes.push(rows.take([['p0', 2]], 'listened'))
    m.turn()
    assert.equal(m.told, 1)
    assert.equal(lines.length, 1)
    assert.match(lines[0] as string, /^data: .*effect\(s\) failed during commit/)
    // A read-again row the backing cannot read: the source breaks inside the commit.
    line.answer = () => Uint8Array.of(1, 1, 0x61, 9)
    line.takes.push(rows.take([['p0', 3]], 'again'))
    assert.throws(() => m.turn())
    assert.equal(lines.length, 1)
  })
})

test('a row read twice is two objects, equal (fold-all.6); a connect() on data makes no call 3 (hold.1)', async () => {
  await withData(({ line, m, rows }) => {
    rows.put('p0', { n: 1 })
    open(line, m)
    const d = m.data('orders')
    line.calls.length = 0
    const one = (d[value] as Record<string, unknown>)['p0']
    const two = (d[value] as Record<string, unknown>)['p0']
    assert.notEqual(one, two)
    assert.deepEqual(one, two)
    d.connect({}, 'v')
    d.connect([])
    assert.ok(!line.calls.some((c) => c.call === 'sub'), 'no call 3')
  })
})

test('the last handle\'s close disposes the source, its listen off going before call 8\'s close; data after it throws', async () => {
  await withData(async ({ line, rows }) => {
    rows.put('p0', 1)
    const p = fero('orders', { server: true })
    line.takes.push(take([OPENED, opened(1)]))
    const mm = (await import('../main.ts')).currentMain() as Main
    mm.turn()
    await settle()
    const h = await p as ServerOpened
    h.data.connect({}, 'v')
    line.calls.length = 0
    assert.equal(await h.close(), true)
    assert.deepEqual(line.calls.map((c) => c.call === 'listen' ? `listen ${c.on}` : c.call), ['listen false', 'close'])
    assert.throws(() => h.data, /closed/)
  })
})

test('two takes in one turn are told as one commit', async () => {
  await withData(({ line, m, rows }) => {
    rows.put('p0', 1)
    rows.put('p3', 1)
    open(line, m)
    const d = m.data('orders')
    const { sets, obj } = mirror()
    d.connect(obj, 'v')
    line.takes.push(rows.take([['p0', 10]], 'listened'), rows.take([['p0', 11], ['p3', 5]], 'listened'))
    m.turn()
    assert.equal(m.told, 1)
    assert.deepEqual(sets, [{ p0: 1, p3: 1 }, { p0: 11, p3: 5 }], 'one commit: the second take\'s first notice of p0 carries the row as the first left it')
  })
})

/** A teller that logs its calls, over `Teller`'s shape; each can be made to throw. */
const fakeTeller = (over: Partial<Record<'begin' | 'notice' | 'again' | 'end' | 'abort', (...a: never[]) => void>> = {}): { t: Teller, log: string[] } => {
  const log: string[] = []
  const t = {
    begin: () => { log.push('begin') },
    notice: () => { log.push('notice') },
    again: () => { log.push('again') },
    end: () => { log.push('end') },
    abort: (why: string) => { log.push(`abort ${why}`) },
    ...over,
  }
  return { t: t as unknown as Teller, log }
}

/** A backing that listens, with a fake teller and a fake source whose node says whether it broke. */
const withTeller = (over: Parameters<typeof fakeTeller>[0] = {}, broken: boolean = false): { k: Backing, log: string[], rows: Rows } => {
  const rows = new Rows()
  rows.put('p0', 1)
  const k = new Backing('orders', io(rows))
  const { t, log } = fakeTeller(over)
  k.bind(t)
  k.data = { [node]: { broken }, dispose: () => {} } as unknown as Data
  k.listen(true, null)
  return { k, log, rows }
}

/** The kind 7 and kind 8 items of a take, as the backing is told them. */
const told = (bytes: Uint8Array): { bytes: Uint8Array, items: ToldItem[] } => ({
  bytes,
  items: readItems(bytes, bytes.length).flatMap((it): ToldItem[] => it.kind === NOTICES ? [{ kind: NOTICES, group: it.group.group, body: it.notices }] : it.kind === AGAIN ? [{ kind: AGAIN, group: it.group.group, body: it.rows }] : []),
})

test('a call after the notices in one take sees data told first (the flush at the first item that is not a notice)', async () => {
  await withData(({ line, m, rows }) => {
    rows.put('p0', 1)
    rows.put('p3', 1)
    line.takes.push(take([LEADERSHIP, leadership(0, true, 1)]))
    open(line, m)
    const d = m.data('orders')
    const { sets, obj } = mirror()
    d.connect(obj, 'v')
    let seen = -1
    m.giveMethods('orders', { peek: { at: 'row', run: () => { seen = sets.length } } })
    line.takes.push(take(...rows.items([['p0', 10]], 'listened'), [CALL, callItem(9, 0, 'peek', null, ['p3'])]))
    m.turn()
    assert.equal(seen, 2, 'the handler ran after the take was told: the initial set and the commit')
    assert.equal(m.told, 1)
  })
})

test('a throw between begin and end ends in abort, naming it; and goes up', () => {
  const { k, log, rows } = withTeller({ notice: () => { throw new Error('a notice threw') } })
  const t = told(rows.take([['p0', 2]], 'listened'))
  assert.throws(() => k.tell(t.bytes, t.items), /a notice threw/)
  assert.deepEqual(log, ['begin', 'abort a notice threw'])
})

test('an end that throws goes up when the source broke, and is a fault line when it stayed whole', () => {
  const boom = { end: () => { throw new Error('end threw') } }
  const a = withTeller(boom, true)
  const ta = told(a.rows.take([['p0', 2]], 'listened'))
  assert.throws(() => a.k.tell(ta.bytes, ta.items), /end threw/)
  const b = withTeller(boom, false)
  const tb = told(b.rows.take([['p0', 2]], 'listened'))
  const said = b.k.tell(tb.bytes, tb.items)
  assert.equal(typeof said, 'object')
  assert.equal(((said as { threw: Error }).threw).message, 'end threw')
})

test('a kind 8 item\'s rows must rise (SHAPES 10.3 kind 8)', () => {
  const { k } = withTeller()
  const w = new Writer(16)
  w.varint(2); w.u8(0)
  w.varint(1); w.u8(0)
  const bytes = w.copy()
  assert.throws(() => k.tell(bytes, [{ kind: AGAIN, group: 0, body: bytes }]), /names row 1 after row 2/)
  const same = new Writer(16)
  same.varint(1); same.u8(0)
  same.varint(1); same.u8(0)
  const twice = same.copy()
  assert.throws(() => k.tell(twice, [{ kind: AGAIN, group: 0, body: twice }]), /names row 1 after row 1/)
})

test('a take with a listened item and a lean one of one group is Node\'s fault', () => {
  const { k, log } = withTeller()
  const w = new Writer(32)
  w.u8(4); w.varint(0); putPosition(w, 0, 9); putValue(w, 3); w.u8(0)
  const at = w.n
  w.u8(0); w.varint(1024); putPosition(w, 0, 10)
  const bytes = w.copy()
  assert.throws(() => k.tell(bytes, [{ kind: NOTICES, group: 0, body: bytes.subarray(0, at) }, { kind: NOTICES, group: 0, body: bytes.subarray(at) }]), /listened and lean items/)
  assert.deepEqual(log, [], 'nothing was told: the items are read whole first')
  // Of two groups, the lean one is passed over, in either order, and only the listened row is told.
  const listened = { kind: NOTICES, group: 0, body: bytes.subarray(0, at) } as const
  const lean = { kind: NOTICES, group: 1, body: bytes.subarray(at) } as const
  for (const items of [[listened, lean], [lean, listened]]) {
    const rows: number[] = []
    const two = withTeller({ notice: ((_f: number, num: number) => { rows.push(num) }) as never })
    two.k.tell(bytes, items)
    assert.deepEqual(two.log, ['begin', 'end'])
    assert.deepEqual(rows, [0], 'only the listened item\'s row is told')
  }
  // One item's notices agree too.
  const one = new Writer(32)
  one.u8(0); one.varint(1024); putPosition(one, 0, 10)
  one.u8(4); one.varint(1025); putPosition(one, 0, 11); putValue(one, 3); one.u8(0)
  const bad = one.copy()
  assert.throws(() => withTeller().k.tell(bad, [{ kind: NOTICES, group: 0, body: bad }]), /a lean take with a row before/)
})

test('a lean group\'s items beside a listened group\'s are passed over, and the listened group\'s told as the commit', () => {
  // Under `group` one thread's lean take made ahead before call 7 comes in the gather beside the
  // other group's first listened take, its read-again (server/DESIGN.md 2.8, "Telling data").
  const { k, log } = withTeller()
  const w = new Writer(32)
  w.u8(0); w.varint(0); putPosition(w, 0, 9)
  const at = w.n
  w.varint(1024); w.u8(0)
  const bytes = w.copy()
  assert.equal(k.tell(bytes, [{ kind: NOTICES, group: 0, body: bytes.subarray(0, at) }, { kind: AGAIN, group: 1, body: bytes.subarray(at) }]), 'told')
  assert.deepEqual(log, ['begin', 'again', 'end'])
  // A lean group alone is passed over, as a lean take is.
  const lean = withTeller()
  assert.equal(lean.k.tell(bytes, [{ kind: NOTICES, group: 0, body: bytes.subarray(0, at) }]), 'none')
  assert.deepEqual(lean.log, [])
  // A plant: one group's read-again beside its own lean notices, the other group lean too. The
  // rule is a group's, so this is still Node's fault, and nothing is told.
  const mixed = withTeller()
  const items = [{ kind: NOTICES, group: 0, body: bytes.subarray(0, at) }, { kind: AGAIN, group: 1, body: bytes.subarray(at) }, { kind: NOTICES, group: 1, body: bytes.subarray(0, at) }] as const
  assert.throws(() => mixed.k.tell(bytes, items), /listened and lean items/)
  assert.deepEqual(mixed.log, [])
})

test('a pass whose cursor does not rise is refused, not made again for ever', () => {
  let n = 0
  const io2: ResLine = {
    read: (_q, buf) => {
      const b = ++n > 5 ? Uint8Array.of(0, 0) : Uint8Array.of(0, 3)
      buf.set(b)
      return b.length
    },
    listen: () => {},
  }
  const k = new Backing('orders', io2)
  const out = { num: 0, key: '', ver: 0, buf: new Uint8Array(0), at: 0, len: 0 } as unknown as Parameters<Backing['find']>[1]
  assert.throws(() => k.pass(out, () => {}), /went from cursor 3 to 3/)
})

test('listening off is call 7 off, and the next take is passed over unread', async () => {
  await withData(({ line, m, rows }) => {
    rows.put('p0', 1)
    open(line, m)
    const d = m.data('orders')
    const h = d.connect({}, 'v')
    assert.deepEqual(line.calls.filter((c) => c.call === 'listen').map((c) => c.on), [true])
    h.disconnect()
    assert.deepEqual(line.calls.filter((c) => c.call === 'listen').map((c) => c.on), [true, false], 'call 7 off, in the same turn')
    const before = m.told
    line.takes.push(take([NOTICES, Uint8Array.from([...ID, 0, 0, 0xff])]))
    m.turn()
    assert.equal(m.told, before, 'a take that comes once data no longer listens is passed over unread')
  })
})

test('after a user\'s dispose of a handle\'s data, the next read of data is a fresh source over the same backing (pick 23)', async () => {
  await withData(async ({ line, rows }) => {
    rows.put('p0', 1)
    const p = fero('orders', { server: true })
    line.takes.push(take([OPENED, opened(1)]))
    const m = (await import('../main.ts')).currentMain() as Main
    m.turn()
    await settle()
    const h = await p as ServerOpened
    const first = h.data
    const a = mirror()
    first.connect(a.obj, 'v')
    first.dispose()
    assert.deepEqual(line.calls.filter((c) => c.call === 'listen').map((c) => c.on), [true, false], 'the dispose is call 7 off')
    const second = h.data
    assert.notEqual(second, first, 'a fresh source')
    assert.equal(h.data, second, 'and the same one for every read after')
    const b = mirror()
    second.connect(b.obj, 'v')
    assert.deepEqual(line.calls.filter((c) => c.call === 'listen').map((c) => c.on), [true, false, true], 'call 7 follows the new source')
    line.takes.push(rows.take([['p0', 5]], 'listened'))
    m.turn()
    assert.deepEqual(b.sets, [{ p0: 1 }, { p0: 5 }], 'the fresh source is told the next take')
    assert.equal(a.sets.length, 1, 'the disposed one is not')
    assert.equal(await h.close(), true)
    assert.deepEqual(line.calls.slice(-2).map((c) => c.call === 'listen' ? `listen ${c.on}` : c.call), ['listen false', 'close'])
    assert.throws(() => h.data, /closed/)
  })
})

test('a key error names no row number (data-backing.2)', () => {
  const rows = new Rows()
  for (let k = 0; k < 7; k++) rows.put(`t${k}`, 1)
  const n = rows.put([7], 1)
  assert.ok(n >= 3)
  const k = new Backing('orders', io(rows))
  try {
    k.keyOf(n as never)
    assert.fail('a key of a number step throws')
  } catch (e) {
    const text = (e as Error).message
    assert.match(text, /not one text step/)
    assert.doesNotMatch(text, /\brow \d/, 'no row number in what a user reads')
  }
})

test('a version past epoch 63 is a plain error, not the codec\'s (pick 26)', () => {
  const w = new Writer(32)
  w.u8(1); w.varint(0); putPosition(w, 64, 1); putValue(w, 1)
  const row = w.copy()
  const k = new Backing('orders', { read: (_q, buf) => { buf.set(row); return row.length }, listen: () => {} })
  const out = { num: 0, key: '', ver: 0, buf: new Uint8Array(0), at: 0, len: 0 } as unknown as Parameters<Backing['find']>[1]
  assert.throws(() => k.find('p0', out), /past epoch 63.*data/)
  const { k: l } = withTeller()
  const n = new Writer(32)
  n.u8(4); n.varint(0); putPosition(n, 64, 9); putValue(n, 3); n.u8(0)
  const bytes = n.copy()
  assert.throws(() => l.tell(bytes, [{ kind: NOTICES, group: 0, body: bytes }]), /past epoch 63.*data/)
})

test('a read grows its room on 0 alone: any other answer that is not a count within the room is a fault', () => {
  for (const bad of [-1, 1.5, Number.NaN, 1 << 20]) {
    const k = new Backing('orders', { read: () => bad, listen: () => {} })
    assert.throws(() => k.size(), /call 6 gave/, String(bad))
  }
})

test('a close whose dispose throws still closes the backing; Main.close still closes the resource on the line', async () => {
  const k = new Backing('orders', io(new Rows()))
  k.data = { dispose: () => { throw new Error('dispose threw') } } as unknown as Data
  assert.throws(() => { k.close() }, /dispose threw/)
  assert.throws(() => k.size(), /is closed/)
  const { line, done } = scripted()
  const m = new Main({
    founding: { voters: 3 },
    print: () => {},
    data: () => ({ data: {} as Data, listening: () => false, tell: () => 'none', close: () => { throw new Error('close threw') } }),
  })
  useMain(m)
  try {
    open(line, m)
    m.data('orders')
    line.calls.length = 0
    assert.throws(() => { m.close('orders') }, /close threw/)
    assert.deepEqual(line.names(), ['close'], 'call 8 close went all the same')
    assert.equal(m.number('orders'), undefined)
  } finally {
    useMain(null)
    done()
  }
})
