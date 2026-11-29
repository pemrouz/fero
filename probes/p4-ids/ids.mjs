// P4's whole path with each row named by a small number id on the fold path.
//
// The judge, the two crossings with the addon, the decoder, data 4's lane and
// the stand-in writers are P4's (probes/p4/p4.mjs), imported. Only how a row
// is named on the fold path changes. Four forms, each run as P4 was read:
//   p4     P4's path, imported unchanged: the control, run in turn with the others
//   a      the same key strings. Each row has a number id from its first
//          write. The judge finds the id from the write's key (one lookup a
//          write), keeps versions in a typed array by id, and puts the id in
//          the record in place of the key. The decoder hands data the key's
//          string from one table by id: the SAME string object each time.
//          data's rows are keyed by their strings, through data 4's lane.
//   b      number keys: as a, but data's rows are keyed by the id itself, in
//          data 4's own array store (key i is slot i), so the fold finds a row
//          by index. data 4's lane is unchanged.
//   b-map  as b, but data's rows sit in data 4's key Map with number keys:
//          what data 4 does with number keys in a keyed source. Not asked;
//          it shows how much of b comes from the index itself.
//   a-lazy as a, but the id table starts empty: each row gets its id at its
//          first write in the run, on the clock. Not asked; a second
//          reader added it to price giving ids and growing the table.
//
//   node ids.mjs <addon.node> <form> check <rows> [batches]   rows equal a plain model; ends `ok p4-ids check`
//   node ids.mjs <addon.node> <form> rate  <rows> [run]       records a second, flat out: 2 s warm-up, 10 s counted
//   node ids.mjs <addon.node> <form> paced <rows> [run]       main-thread time per batch at 50,000 writes a second, 60 s
//   node ids.mjs <addon.node> <form> parts <rows> [run]       where the time goes (not part of the reading)
//   node --expose-gc ids.mjs <addon.node> <form> live <rows>  the heap once collected (not part of the reading)
//
// Each prints one JSON line. DATA_DIR names the data checkout, as for P4.
// P4_PLANT plants a known mistake for `check` (overlay, version, fold, name);
// the check must then fail. P4_WARM, P4_COUNT and P4_SECONDS shorten the
// timed modes for a smoke run; the reading uses the defaults.

import { createRequire } from 'node:module'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import { performance } from 'node:perf_hooks'
import { BATCH, SLOTS, Leader, Writers, dataDir, setup as setupP4, slotOf } from '../p4/p4.mjs'
import { rate, paced, mem, round, watchGc } from '../p4-ways/measure.mjs'

const FORMS = ['p4', 'a', 'b', 'b-map', 'a-lazy']

// A key step that names a row by its id. SHAPES 5.1 has tag 1 (text) and 2
// (a number, a user's key); a row's id is neither, so the probe gives it a
// tag of its own. It costs the same bytes as tag 2: one tag byte and a varint.
const ROW_ID = 3

// ── the id table ──────────────────────────────────────────────────────────
// One array from id to the key's string, and one Map from the key back to
// its id. A row takes the next id when it is first written. It lives in
// JavaScript, beside the leader, and is the same for a and b.

export class Names {
  constructor(keys) {
    this.keyOf = keys // the strings the rows were first written with
    this.ids = new Map()
    for (let i = 0; i < keys.length; i++) this.ids.set(keys[i], i)
  }

  idOf(key) {
    let id = this.ids.get(key)
    if (id === undefined) {
      id = this.keyOf.length // a new row: the next id (P4's writers never make one)
      this.keyOf.push(key)
      this.ids.set(key, id)
    }
    return id
  }
}

// P4's encoder, with one more call: a record whose row is named by its id.
// p4.mjs does not export its encoder, so it is reached through a Leader's own.
const idEncoders = new WeakMap()
function idEncoder(Out) {
  let C = idEncoders.get(Out)
  if (C) return C
  C = class extends Out {
    // P4's `record`, line for line, but for the row's step: tag ROW_ID and
    // the id as a varint, in place of tag 1 and the key's text.
    recordId(type, seq, callId, writeNo, id, field, value) {
      const u = this.u8
      const at = this.p
      this.p = at + 1
      u[this.p++] = type
      this.varint(seq)
      this.dv.setUint32(this.p, 0x0b5e55ed, true) // P4's session id
      this.dv.setUint32(this.p + 4, 0x00000004, true)
      this.p += 8
      this.varint(callId)
      this.varint(writeNo)
      if (field === undefined) {
        u[this.p++] = 1
        u[this.p++] = ROW_ID
        this.varint(id)
      } else {
        u[this.p++] = 2
        u[this.p++] = ROW_ID
        this.varint(id)
        u[this.p++] = 1
        this.text(field)
      }
      if (type !== 2) this.value(value)
      const len = this.p - at - 1
      if (len < 0x80) u[at] = len
      else {
        let s = 1
        for (let x = len; x >= 0x80; x = Math.floor(x / 128)) s++
        u.copyWithin(at + s, at + 1, this.p)
        const end = this.p + s - 1
        this.p = at
        this.varint(len)
        this.p = end
      }
      if (this.p > this.u8.length - 65536) throw new Error('p4-ids: the hand-in buffer is full')
    }
  }
  idEncoders.set(Out, C)
  return C
}

// ── the leader, naming rows by id ─────────────────────────────────────────
// P4's Leader with three of its steps changed: the judge finds each write's
// id first, judges against versions kept by id, and encodes the id; the fold
// reads the id and names the row by it. The crossings and the cycle are P4's.

export class IdLeader extends Leader {
  // form 'a': data's rows are keyed by the key's string; 'b': by the id.
  constructor(addon, lane, names, rows, form) {
    super(addon, lane, null)
    this.names = names
    this.byKey = form === 'a'
    this.vers = new Uint32Array(rows) // each row's committed version, by id
    this.foldVers = this.vers // where the fold keeps them (a planted mistake swaps it)
    this.wid = new Int32Array(4096) // the batch's writes, each named by its row's id
    this.out = new (idEncoder(this.out.constructor))(4 << 20)
  }

  // Each write's key to its row's id: one lookup in the id table a write.
  name(writes, n) {
    const wid = this.wid
    const names = this.names
    for (let w = 0; w < n; w++) wid[w] = names.idOf(writes[w].key)
  }

  // P4's judge by id: the overlay (the log-end state) is a Map by id, the
  // committed versions a typed array by id. The slot is still the hash of
  // the key, as in P4.
  judgeIds(writes, n) {
    const out = this.out
    out.p = 0
    const ov = this.overlay
    const vers = this.vers
    const seqs = this.slotSeq
    const ans = this.ans
    const wid = this.wid
    let passed = 0
    for (let w = 0; w < n; w++) {
      const wr = writes[w]
      const id = wid[w]
      let cur = ov.get(id)
      if (cur === undefined) cur = vers[id]
      if (cur !== wr.guard) {
        ans[w] = -1
        this.refused++
        continue
      }
      const slot = slotOf(wr.key)
      const seq = ++seqs[slot]
      ov.set(id, seq)
      ans[w] = seq
      out.recordId(0, seq, ++this.callId, ++this.streamNo[slot], id, wr.field, wr.value)
      passed++
    }
    return passed
  }

  judge(writes, n) {
    this.name(writes, n)
    return this.judgeIds(writes, n)
  }

  // P4's fold, but for the row's step: it reads the id, and names the row by
  // the key's string from the id table (a) or by the id itself (b). The
  // version goes into the typed array by id, not a Map by key.
  fold(bytes) {
    const d = this.in
    const u = d.u8
    const keyOf = this.names.keyOf
    const vers = this.foldVers
    const byKey = this.byKey
    let total = 0
    d.p = 0
    while (d.p < bytes) {
      const end = d.p + 5 + d.u32(d.p + 1)
      d.p += 5 + 18
      while (d.p < end) {
        const b = d.p
        const blen = d.u32(b)
        const count = d.u32(b + 55)
        d.p = b + 59
        const recs = this.recs
        for (let i = 0; i < count; i++) {
          const rlen = d.varint()
          const rend = d.p + rlen
          const kb = u[d.p++]
          const type = kb & 3
          if (kb & 0x80) while (u[d.p++] & 0x80);
          const seq = d.varint()
          d.p += 8
          d.varint()
          d.varint()
          if (kb & 0x40) {
            d.p += d.varint()
            d.p += 2
            d.varint()
          }
          const nk = d.varint()
          d.p++ // the row's step tag: ROW_ID
          const id = d.varint()
          const row = byKey ? keyOf[id] : id
          let key
          if (nk === 1) key = [row]
          else if (nk === 2) key = [row, d.step()]
          else {
            key = [row]
            for (let j = 1; j < nk; j++) key.push(d.step())
          }
          const at = kb & 0x20 ? d.step() : undefined
          const value = type === 2 ? undefined : d.value()
          recs[i] = { type, key, value, at }
          d.p = rend
          vers[id] = seq
        }
        recs.length = count
        if (this.timed) {
          const t = performance.now()
          this.lane(recs)
          this.tLane += performance.now() - t
        } else this.lane(recs)
        total += count
        this.batches++
        d.p = b + blen
      }
      d.p = end
    }
    return total
  }
}

// ── setup ─────────────────────────────────────────────────────────────────
// As P4's setup: the addon, data 4, a million (or ten thousand) rows of three
// fields, the lane, the leader and P4's writers. The writers name each row by
// its key's string, as P4's do. Only data's store and the leader differ.

const row0 = (i) => ({ name: 'user', n: i, tags: ['a', 'b'] })

export async function setup(addonPath, rows, form) {
  if (form === 'p4') return setupP4(addonPath, rows)
  const addon = createRequire(import.meta.url)(addonPath)
  addon.reset()
  const D = await import(pathToFileURL(join(dataDir(), 'api', 'index.ts')).href)
  const { Store } = await import(pathToFileURL(join(dataDir(), 'kernel', 'store.ts')).href)
  const keys = new Array(rows)
  for (let i = 0; i < rows; i++) keys[i] = 'u' + i
  let src
  if (form === 'a' || form === 'a-lazy') {
    // As P4: data adopts one object as the row table, keyed by the strings.
    const init = {}
    for (let i = 0; i < rows; i++) init[keys[i]] = row0(i)
    src = D.$(init)
  } else if (form === 'b') {
    // data 4's lane serves only keyed (object-born) sources, and data 4 keeps
    // number keys by index only in its array store, which it gives to
    // array-born sources. So the source is made keyed and given that store:
    // key i is slot i. The lane and the write path are data 4's, unchanged.
    const arr = new Array(rows)
    for (let i = 0; i < rows; i++) arr[i] = row0(i)
    src = D.$({})
    src[D.node].store = Store.adoptArray(arr)
  } else {
    // b-map: rows added through the lane with number keys; data 4 keeps them
    // in its key Map (number to slot) and an array of rows.
    src = D.$({})
    const load = D.lane(src, { onReject: (r) => { throw r.error } })
    for (let i = 0; i < rows; ) {
      const recs = []
      for (let k = 0; k < 65536 && i < rows; k++, i++) recs.push({ type: 1, key: [i], value: row0(i) })
      load(recs)
    }
  }
  const lane = D.lane(src, { origin: Symbol('p4'), onReject: (r) => { throw r.error } })
  // a-lazy: the id table starts empty, so each row takes its id at its
  // first write in the run (data's rows are made here, as in P4).
  const names = new Names(form === 'a-lazy' ? [] : keys)
  const leader = new IdLeader(addon, lane, names, rows, form === 'a' || form === 'a-lazy' ? 'a' : 'b')
  const writers = new Writers(rows, keys)
  return { addon, D, src, keys, names, leader, writers }
}

// ── where the time goes ───────────────────────────────────────────────────
// P4's parts measure, with the judge's first step (each write's key to its
// id) timed apart for a and b. Not part of the reading: the timers add a
// little to each part. Each garbage collection pause is also filed under the
// part it fell in (a pause runs inside whatever code was running), so each
// part is given with its pauses and without them.

const PARTS = ['writers', 'names', 'judge', 'handIn', 'take', 'decode', 'lane']

async function parts(ctx, warmS = 2, countS = 5) {
  const { leader, writers, addon } = ctx
  const split = typeof leader.judgeIds === 'function'
  const t = { writers: 0, names: 0, judge: 0, handIn: 0, take: 0, decode: 0, lane: 0 }
  // Each counted batch's marks: the start, then the end of writers, names,
  // judge, handIn, take, the decode up to the lane, the lane, and the fold.
  const cap = 1 << 17
  const M = new Float64Array(cap * 9)
  let l0 = 0
  let l1 = 0
  const lane = leader.lane
  leader.lane = (recs) => {
    l0 = performance.now()
    const r = lane(recs)
    l1 = performance.now()
    return r
  }
  let recs = 0
  let n = 0
  const one = (timed) => {
    const t0 = performance.now()
    writers.make(BATCH)
    const t1 = performance.now()
    let tn = t1
    let passed
    if (split) {
      leader.name(writers.writes, BATCH)
      tn = performance.now()
      passed = leader.judgeIds(writers.writes, BATCH)
    } else passed = leader.judge(writers.writes, BATCH)
    const t2 = performance.now()
    addon.handIn(leader.out.u8, leader.out.p, passed)
    const t3 = performance.now()
    const bytes = addon.take(leader.takeBuf)
    const t4 = performance.now()
    leader.tLane = 0
    const r = leader.fold(bytes)
    const t5 = performance.now()
    leader.records += r
    leader.overlay.clear()
    writers.answer(leader.ans, BATCH)
    if (timed) {
      t.writers += t1 - t0
      t.names += tn - t1
      t.judge += t2 - tn
      t.handIn += t3 - t2
      t.take += t4 - t3
      t.decode += t5 - t4 - leader.tLane
      t.lane += leader.tLane
      if (n < cap) {
        const b = n * 9
        M[b] = t0
        M[b + 1] = t1
        M[b + 2] = tn
        M[b + 3] = t2
        M[b + 4] = t3
        M[b + 5] = t4
        M[b + 6] = l0
        M[b + 7] = l1
        M[b + 8] = t5
      }
      n++
      recs += r
    }
  }
  leader.timed = true
  const go = async (ms, timed) => {
    const t0 = performance.now()
    while (performance.now() - t0 < ms) {
      for (let k = 0; k < 64; k++) one(timed)
      await new Promise((r) => setImmediate(r))
    }
  }
  await go(warmS * 1000, false)
  const gc = watchGc()
  await go(countS * 1000, true)
  const g = await gc.stop()
  leader.timed = false
  leader.lane = lane
  if (n > cap) throw new Error('p4-ids: more counted batches than the parts measure keeps')
  // File each pause: find its batch by start time, then its part.
  const paused = { writers: 0, names: 0, judge: 0, handIn: 0, take: 0, decode: 0, lane: 0, between: 0 }
  const PART_OF = ['writers', 'names', 'judge', 'handIn', 'take', 'decode', 'lane', 'decode']
  for (let j = 0; j < g.length; j += 3) {
    const at = g[j]
    let lo = 0
    let hi = n - 1
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1
      if (M[mid * 9] <= at) lo = mid
      else hi = mid - 1
    }
    const b = lo * 9
    let where = 'between'
    if (M[b] <= at && at <= M[b + 8]) {
      for (let k = 0; k < 8; k++) {
        if (at < M[b + k + 1] || k === 7) {
          where = PART_OF[k]
          break
        }
      }
    }
    paused[where] += g[j + 1]
  }
  const ns = {}
  const gcNs = {}
  const without = {}
  for (const k of PARTS) {
    ns[k] = round((t[k] * 1e6) / recs, 1)
    gcNs[k] = round((paused[k] * 1e6) / recs, 1)
    without[k] = round(((t[k] - paused[k]) * 1e6) / recs, 1)
  }
  ns.total = round(PARTS.reduce((a, k) => a + ns[k], 0), 1)
  gcNs.total = round(PARTS.reduce((a, k) => a + gcNs[k], 0), 1)
  without.total = round(PARTS.reduce((a, k) => a + without[k], 0), 1)
  gcNs.between = round((paused.between * 1e6) / recs, 1)
  return { batches: n, records: recs, nsPerRecord: ns, gcNsPerRecord: gcNs, nsPerRecordWithoutPauses: without, pauses: g.length / 3, bytesPerRecord: round(leader.out.p / BATCH, 1) }
}

// ── what each form keeps ──────────────────────────────────────────────────
// The heap once the garbage is collected: run flat out for 3 s, so most rows
// have been written again, then collect twice and read the heap. Needs
// --expose-gc. Not part of the reading.

async function live(ctx, work) {
  await rate(work, BATCH, 1, 2)
  const m0 = process.memoryUsage()
  globalThis.gc()
  globalThis.gc()
  const m = process.memoryUsage()
  return { beforeHeapMB: round(m0.heapUsed / 1e6, 1), liveHeapMB: round(m.heapUsed / 1e6, 1), externalMB: round(m.external / 1e6, 1), rssMB: round(m.rss / 1e6, 1) }
}

// ── the check ─────────────────────────────────────────────────────────────
// P4's check: batches through the whole path, then the end state against a
// plain model fed the same writes one by one: every row, every version, every
// count. One write in 50 carries a wrong version, so the guard must refuse it.
// The model names rows by their keys, as P4's does.

async function check(ctx, form, batches, plant) {
  const { leader, writers, keys, names, src, addon, D } = ctx
  if (plant === 'overlay') leader.overlay = { get() {}, set() {}, clear() {} }
  else if (plant === 'version') leader.foldVers = new Uint32Array(keys.length)
  else if (plant === 'fold') {
    const lane = leader.lane
    leader.lane = (recs) => lane(recs.slice(0, -1))
  } else if (plant === 'name') {
    // the key to id lookup gives a neighbour's id, one write in 64
    const idOf = names.idOf.bind(names)
    let c = 0
    names.idOf = (key) => {
      const id = idOf(key)
      return ++c % 64 === 0 ? id ^ 1 : id
    }
  } else if (plant) throw new Error(`p4-ids: no planted mistake named ${plant}`)
  writers.stale = 50
  const mRows = new Map()
  const mVer = new Map()
  for (let i = 0; i < keys.length; i++) {
    mRows.set(keys[i], row0(i))
    mVer.set(keys[i], 0)
  }
  const mSeq = new Uint32Array(SLOTS)
  let mPassed = 0
  let mRefused = 0
  let stale = 0
  let bad = 0
  for (let b = 0; b < batches; b++) {
    writers.make(BATCH)
    for (let w = 0; w < BATCH; w++) {
      const wr = writers.writes[w]
      if (wr.guard !== writers.ver[wr.i]) stale++
      if (mVer.get(wr.key) !== wr.guard) {
        mRefused++
        continue
      }
      const seq = ++mSeq[slotOf(wr.key)]
      mVer.set(wr.key, seq)
      mPassed++
      const row = mRows.get(wr.key)
      mRows.set(wr.key, wr.field === undefined ? structuredClone(wr.value) : { ...row, [wr.field]: wr.value })
    }
    const before = leader.records
    const passed = leader.cycle(writers.writes, BATCH)
    if (leader.records - before !== passed) bad++
    writers.answer(leader.ans, BATCH)
  }
  const node = src[D.node]
  let rowsDiffer = 0
  let versionsDiffer = 0
  for (let i = 0; i < keys.length; i++) {
    const k = keys[i]
    const id = names.ids.get(k)
    const got = form === 'a' || form === 'a-lazy' ? node.get(k) : node.get(id)
    if (JSON.stringify(got) !== JSON.stringify(mRows.get(k))) rowsDiffer++
    if ((id === undefined ? 0 : leader.vers[id]) !== mVer.get(k)) versionsDiffer++ // a-lazy: a row never written has no id
  }
  const rowsInData = node.rowCount()
  const st = new Float64Array(8)
  addon.stats(st)
  const r = {
    form,
    rows: keys.length,
    rowsInData,
    batches,
    writes: batches * BATCH,
    passed: leader.records,
    refused: leader.refused,
    modelPassed: mPassed,
    modelRefused: mRefused,
    staleGuardsMade: stale,
    rowsDiffer,
    versionsDiffer,
    cyclesWithLostRecords: bad,
    addon: { recordsIn: st[0], batches: st[1], nextOffset: st[2], itemsTaken: st[3], bytesTaken: st[4], callsIn: st[5], callsTake: st[6], waiting: st[7] },
    foldedBatches: leader.batches,
    store: { ident: node.store.ident, adopted: node.store.obj !== null, keyMap: node.store.keySlot.size },
  }
  r.ok =
    rowsDiffer === 0 &&
    versionsDiffer === 0 &&
    bad === 0 &&
    rowsInData === keys.length &&
    leader.records === mPassed &&
    leader.refused === mRefused &&
    st[0] === mPassed &&
    st[2] === mPassed &&
    st[7] === 0 &&
    st[1] === leader.batches &&
    mRefused >= stale &&
    stale > 0
  return r
}

// ── main ──────────────────────────────────────────────────────────────────

const [addonPath, form, mode, rowsArg, extra] = process.argv.slice(2)
const rows = Number(rowsArg ?? 10_000)
if (!addonPath || !FORMS.includes(form) || !['check', 'rate', 'paced', 'parts', 'live'].includes(mode) || !(rows > 0) || (mode === 'check' && form === 'p4')) {
  console.error('usage: node ids.mjs <addon.node> p4|a|b|b-map|a-lazy check|rate|paced|parts|live <rows> [batches|run]  (check: not p4)')
  process.exit(2)
}
const tLoad = performance.now()
const ctx = await setup(addonPath, rows, form)
const loadS = round((performance.now() - tLoad) / 1000, 2)
const head = { probe: 'p4-ids', form, mode, rows, node: process.version, loadS }
const { leader, writers } = ctx
const work = {
  make: () => writers.make(BATCH),
  run: () => {
    const r0 = leader.records
    leader.cycle(writers.writes, BATCH)
    return leader.records - r0
  },
  after: () => writers.answer(leader.ans, BATCH),
}
// a-lazy only: how many rows had their id when the 2 s of warm-up ended,
// and at the end, so the ids given inside the counted time are known.
let idsWarm = null
const ids = () => (form === 'a-lazy' ? { idsAtWarmEnd: idsWarm, idsAtEnd: ctx.names.keyOf.length } : {})
if (form === 'a-lazy') {
  const run = work.run
  const t0 = performance.now()
  work.run = () => {
    if (idsWarm === null && performance.now() - t0 >= 2000) idsWarm = ctx.names.keyOf.length
    return run()
  }
}
if (mode === 'check') {
  const plant = process.env.P4_PLANT || null
  const r = await check(ctx, form, Number(extra ?? 2000), plant)
  console.log(JSON.stringify({ ...head, plant, ...r }))
  if (!r.ok) {
    console.log(`FAILED p4-ids check, form ${form}, at ${rows} rows${plant ? ` (planted: ${plant})` : ''}`)
    process.exit(1)
  }
  console.log(`ok p4-ids check: form ${form}, ${rows} rows, ${r.writes} writes, ${r.passed} folded, ${r.refused} refused, rows and versions equal the model`)
} else if (mode === 'rate') {
  const r = await rate(work, BATCH, Number(process.env.P4_WARM ?? 2), Number(process.env.P4_COUNT ?? 10))
  console.log(JSON.stringify({ ...head, run: Number(extra ?? 0), ...r, refused: leader.refused, ...ids(), ...mem() }))
} else if (mode === 'paced') {
  const r = await paced(work, BATCH, Number(process.env.P4_SECONDS ?? 60))
  console.log(JSON.stringify({ ...head, run: Number(extra ?? 0), ...r, refused: leader.refused, ...ids(), ...mem() }))
} else if (mode === 'parts') {
  const r = await parts(ctx)
  console.log(JSON.stringify({ ...head, run: Number(extra ?? 0), ...r, ...mem() }))
} else if (mode === 'live') {
  const r = await live(ctx, work)
  console.log(JSON.stringify({ ...head, ...r }))
}
