// The backing seam for the stacked form: data's store, held as bytes in Rust.
//
// Built from probes/p4-perf/reads/backing.mjs (itself P4-rust-judge's, by
// way of probes/p4-perf/main), keeping only the ways the stacked form uses:
//
//   lean     with nothing listening to the source, data is told nothing per
//            row (probes/p4-perf/main): the notices are lean (flags, key,
//            version) and are not walked. Reads go to Rust, which shows the
//            rows as of the last take, so a read sees what a commit would
//            have shown.
//   ids      with a listener, data keys rows by slot number, not by text
//            (probes/p4-perf/reads): a change record's key is the row's
//            slot, which each notice carries, so every view's table holds
//            numbers and no key string is made per change. A read by text
//            key still crosses to Rust.
//   fields   change records are made with only the fields the listeners
//            declare (a projection, probes/p4-perf/reads way 2); with none
//            declared, whole rows with the shaped decoder.
//   shaped   a read by key makes the whole row with the shaped decoder
//            (probes/p4-perf/reads way 4b); so does a call's row
//            (probes/p4-perf/main's calls that bring their row).
//
//   memo     (probes/p4-perf/memo, the one way added to the stacked form's
//            copy) a read by key keeps the row it hands out, by its slot:
//            the row and its version in arrays by slot, a bit a slot while
//            it is kept, and a Map from the text key to the slot. A read of a
//            kept row gives the same object (===) and does not cross. At each
//            take, while the memo holds anything, every row a notice names is
//            dropped by its slot, so a row is given again until it changes.
//            'strong' keeps the rows; 'weak' keeps them by WeakRef, so a row
//            app code let go of can be collected.
//
// Rust never makes a JavaScript row, runs a view or runs app code: it finds
// rows, compares versions and copies bytes.

import { In } from './codec.mjs'
import { Shaped, projector } from './make.mjs'

const ENC = new TextEncoder()
const EMPTY = Object.freeze([])
const UNSET = Symbol('unset')

// Notice flags, as the addon writes them (src/store.rs).
const N_OP = 3
const N_PREV = 4
const N_SAME = 8
const OPS = ['update', 'add', 'remove']

// A change record for data's operators and sinks. Its row and prev are made
// from the notice bytes on first read, inside the commit. Read after the
// commit, they are refused, loudly: the probe keeps no bytes past it.
class Change {
  constructor(op, key, store, gen, rowAt, rowLen, prevAt, prevLen, prevOf) {
    this.op = op
    this.key = key
    this.path = EMPTY // a whole-row change: the notice does not say which field
    this.s = store
    this.g = gen
    this.ra = rowAt
    this.rl = rowLen
    this.pa = prevAt
    this.pl = prevLen
    this.po = prevOf // an earlier change in the same commit whose prev this one keeps
    this.r = UNSET
    this.p = UNSET
  }

  get row() {
    if (this.r === UNSET) this.r = this.s.made(this.g, this.ra, this.rl)
    return this.r
  }

  get prev() {
    if (this.p === UNSET) this.p = this.po !== null ? this.po.prev : this.s.made(this.g, this.pa, this.pl)
    return this.p
  }
}

export class BytesStore {
  constructor(addon, opts = {}) {
    this.a = addon
    // The fields data's SourceNode reads on its store: not adopted, not an
    // array, no packed slots of objects.
    this.obj = null
    this.okeys = null
    this.ident = false
    this.slots = EMPTY
    this.slotKey = EMPTY
    this.keySlot = null
    this.nextKey = 0
    this.holes = 0
    this.kb = new Uint8Array(1 << 16)
    this.vb = new Uint8Array(1 << 20)
    this.vres = new Float64Array(2)
    this.res = new Float64Array(2)
    this.vlast = undefined
    this.lastKey = undefined
    this.lastSlot = -1
    // Reads by key: whole rows, shaped.
    this.vin = new Shaped(this.vb)
    // Change records: only the declared fields, or whole rows, shaped.
    this.fields = opts.fields ?? null
    this.project = this.fields !== null ? projector(this.fields) : null
    this.ids = !!opts.ids
    // The notices of the commit being told, and a decoder for made rows.
    this.gen = 0
    this.nb = null
    this.nin = null
    this.min = null
    this.told = 0
    this.made_ = 0
    // The check's planted mistake: one change a commit not told (plantSkip).
    this.plantSkip = 0
    // The memo of rows handed out by a read by key (null: off).
    this.memo = opts.memo ?? null
    if (this.memo !== null && this.memo !== 'strong' && this.memo !== 'weak') throw new Error(`p4-perf-memo: no memo named ${this.memo}`)
    this.weak = this.memo === 'weak'
    this.mk = this.memo !== null ? new Map() : null // text key -> slot, for every key read by key
    this.mr = null // slot -> the row the memo holds (or its WeakRef)
    this.mv = null // slot -> that row's version
    this.mf = null // a bit a slot, set while the memo holds the row: what a take reads
    this.live = 0 // rows the memo holds
    this.kept = 0 // rows put in the memo
    this.drops = 0 // rows dropped because a notice named them
    // The memo's planted mistakes: the take drops nothing; the memo keeps nothing.
    this.plantNoDrop = false
    this.plantNoKeep = false
  }

  // A key's bytes in this.kb; returns its length.
  keyBytes(key) {
    if (typeof key !== 'string') throw new Error(`p4-perf-best: a read by key takes text, not ${typeof key}`)
    const n = key.length
    const b = this.kb
    for (let i = 0; i < n; i++) {
      const c = key.charCodeAt(i)
      if (c >= 0x80) return ENC.encodeInto(key, b).written
      b[i] = c
    }
    return n
  }

  // A change record's row from n bytes at p of the decoder d's buffer.
  makeAt(d, p) {
    this.made_++
    d.p = p
    return this.project !== null ? this.project(d) : d.value()
  }

  // ── reads ─────────────────────────────────────────────────────────────────

  get size() {
    return this.a.size()
  }

  has(key) {
    if (typeof key === 'number') return this.a.rowAt(key, this.vb) >= 0
    return this.a.slotOf(this.kb, this.keyBytes(key)) >= 0
  }

  // A read by key: one crossing, the whole row made by the shaped decoder.
  // By slot number (ids), the row as a change record would give it.
  get(key) {
    if (typeof key === 'number') return this.getSlot(key)
    const mk = this.mk
    if (mk !== null) return this.getMemo(mk, key)
    const n = this.a.get(this.kb, this.keyBytes(key), this.vb, this.vres)
    if (n < 0) return undefined
    this.vlast = this.vres[0]
    this.vin.p = 0
    return this.vin.value()
  }

  // A read by key with the memo: a row kept since its row last changed is
  // given again, with no crossing. Otherwise one crossing, which also gives
  // the row's slot; the row is made as the stacked form makes it, and kept.
  getMemo(mk, key) {
    const at = mk.get(key)
    if (at !== undefined && (this.mf[at >>> 5] & (1 << (at & 31))) !== 0) {
      const r = this.weak ? this.mr[at].deref() : this.mr[at]
      if (r !== undefined) {
        this.vlast = this.mv[at]
        return r
      }
    }
    const n = this.a.get(this.kb, this.keyBytes(key), this.vb, this.vres, 1)
    if (n < 0) return undefined
    const v = this.vres[0]
    const slot = this.vres[1]
    this.vlast = v
    this.vin.p = 0
    const row = this.vin.value()
    if (this.plantNoKeep) return row
    if (at !== slot) mk.set(key, slot)
    if (this.mr === null || slot >= this.mr.length) this.growSlots(slot)
    const w = slot >>> 5
    const bit = 1 << (slot & 31)
    if ((this.mf[w] & bit) === 0) {
      this.mf[w] |= bit
      this.live++
    }
    this.mr[slot] = this.weak ? new WeakRef(row) : row
    this.mv[slot] = v
    this.kept++
    return row
  }

  // The arrays by slot, made at the memo's first row, as long as the rows:
  // the rows (a packed array, made by push: V8 keeps an array made with
  // `new Array(n)` past 100,000 as a dictionary), their versions, and a bit
  // a slot (125 KB at a million rows: the take tests it for every notice).
  growSlots(slot) {
    const old = this.mr
    const n = Math.max(this.a.size(), slot + 1, old === null ? 0 : 2 * old.length, 1024)
    const mr = []
    for (let i = 0; i < n; i++) mr.push(old !== null && i < old.length ? old[i] : undefined)
    const mv = new Float64Array(n)
    const mf = new Int32Array((n + 31) >>> 5)
    if (old !== null) {
      mv.set(this.mv)
      mf.set(this.mf)
    }
    this.mr = mr
    this.mv = mv
    this.mf = mf
  }

  // Rows the memo holds (a weak memo counts the rows it lost, until dropped).
  memoSize() {
    return this.live
  }

  // The rows the memo holds, as [key, row, version] (the checks).
  *memoRows() {
    if (this.mk === null) return
    for (const [key, at] of this.mk) {
      if ((this.mf[at >>> 5] & (1 << (at & 31))) === 0) continue
      yield [key, this.weak ? this.mr[at].deref() : this.mr[at], this.mv[at]]
    }
  }

  // Empties the memo of its rows (the read runs, between passes). The key
  // index stays, as it does when a notice drops a row; `keys` empties it too.
  memoClear(keys = false) {
    if (this.mk === null) return
    if (keys) this.mk.clear()
    this.live = 0
    if (this.mr !== null) {
      this.mr.fill(undefined)
      this.mf.fill(0)
    }
  }

  // Drops from the memo each row a lean notice names: flags, the key's
  // text, the version, the slot (the memo's forms turn the slot on).
  dropLean(u, n) {
    if (this.plantNoDrop) return
    const mr = this.mr
    const mf = this.mf
    let p = 0
    let drops = 0
    while (p < n) {
      p++ // the flags
      // Varints as codec.mjs reads them: shifts below 28 bits (a key's
      // length and a slot always are), a multiply past them. `2 ** s` in
      // this loop cost about 60 ns a notice.
      let b = u[p++]
      let len = b & 0x7f
      for (let s = 7; b & 0x80; s += 7) {
        b = u[p++]
        len = s < 28 ? len | ((b & 0x7f) << s) : len + (b & 0x7f) * 2 ** s
      }
      p += len // the key's text
      while (u[p++] & 0x80); // the version
      b = u[p++]
      let slot = b & 0x7f
      for (let s = 7; b & 0x80; s += 7) {
        b = u[p++]
        slot = s < 28 ? slot | ((b & 0x7f) << s) : slot + (b & 0x7f) * 2 ** s
      }
      const w = slot >>> 5
      const bit = 1 << (slot & 31)
      if ((mf[w] & bit) !== 0) {
        mf[w] &= ~bit
        mr[slot] = undefined
        drops++
      }
    }
    this.live -= drops
    this.drops += drops
  }

  getSlot(slot) {
    const n = this.a.rowAt(slot, this.vb)
    if (n < 0) return undefined
    const d = this.vin
    if (this.project === null) {
      d.p = 0
      return d.value()
    }
    return this.makeAt(d, 0)
  }

  // A row's version as data knows it: kept from the read that made the row.
  verOf() {
    return this.vlast
  }

  // A whole row with P4's own decoder, skipping every way (the check's reads).
  read(key) {
    const n = this.a.get(this.kb, this.keyBytes(key), this.vb, this.vres)
    if (n < 0) return undefined
    this.vlast = this.vres[0]
    const d = new In(this.vb)
    return d.value()
  }

  slotOf(key) {
    const s = this.a.slotOf(this.kb, this.keyBytes(key))
    this.lastKey = key
    this.lastSlot = s
    return s < 0 ? undefined : s
  }

  rowAt(slot) {
    if (slot === this.lastSlot) return this.get(this.lastKey)
    return this.getSlot(slot)
  }

  // A full pass, in slot order, rows made as change records make them (for
  // a view's first pass when it is built).
  each(fn) {
    const buf = new Uint8Array(1 << 20)
    const d = new Shaped(buf)
    const res = this.res
    let start = 0
    for (;;) {
      const n = this.a.dump(start, buf, res, this.ids ? 1 : 0)
      const next = res[1]
      d.p = 0
      while (d.p < n) {
        let k
        if (this.ids) {
          k = d.varint()
          const kl = d.varint()
          d.p += kl
        } else k = d.str(d.varint())
        const len = d.varint()
        const at = d.p
        const row = this.makeAt(d, at)
        d.p = at + len
        fn(k, row)
      }
      if (next === start) return
      start = next
    }
  }

  *entries() {
    const all = []
    this.each((k, r) => all.push([k, r]))
    yield* all
  }

  *keys() {
    const all = []
    this.each((k) => all.push(k))
    yield* all
  }

  snapshot() {
    const m = new Map()
    this.each((k, r) => m.set(k, r))
    return m
  }

  // ── data's own writes through its store (not the log path) ───────────────

  putRow() {
    throw new Error('p4-perf-best: data writes through the log only in this probe')
  }

  writeSlot(slot, row) {
    this.putRow(this.lastKey, row)
  }

  updateLive(key, row) {
    this.putRow(key, row)
  }

  set(key, row) {
    this.putRow(key, row)
  }

  del() {
    throw new Error('p4-perf-best: data removes through the log only in this probe')
  }

  mintKey() {
    throw new Error('p4-perf-best: the byte store is keyed by text; it mints no keys')
  }

  promote() {}
  materializeKeys() {}
  compact() {}

  // ── telling data ──────────────────────────────────────────────────────────

  // A row made from the notice bytes of the commit being told.
  made(gen, at, len) {
    if (gen !== this.gen) throw new Error('p4-perf-best: a change record read after its commit')
    if (at < 0) return undefined
    return this.makeAt(this.min, at)
  }

  // Lean notices, while nothing listens: nothing is told per row. `records`
  // is the count the take gave. A listener needs the full notices (the
  // stacked form sets them at setup, when its listener is attached).
  tellLean(src, nb, n, records) {
    this.gen++
    if (src.children.length !== 0 || src.effects.length !== 0) throw new Error('p4-perf-best: lean notices with a listener')
    if (this.live !== 0) this.dropLean(nb, n)
    this.told += records
    return records
  }

  // Tells data which rows changed, as one commit: the n bytes of notices the
  // addon's take filled into nb. Returns the records told.
  tell(src, nb, n) {
    if (nb !== this.nb) {
      this.nb = nb
      this.nin = new In(nb)
      this.min = new Shaped(nb)
    }
    const gen = ++this.gen
    const d = this.nin
    const u = nb
    const pending = src.pending
    const ids = this.ids
    // The memo's drops, while it holds anything: by the slot each notice carries.
    if (this.mk !== null && !ids) throw new Error('p4-perf-memo: the memo needs the slot in each notice')
    const mr = this.live !== 0 && !this.plantNoDrop ? this.mr : null
    const mf = this.mf
    let drops = 0
    let records = 0
    let changes = 0
    src.runtime.batch(() => {
      d.p = 0
      while (d.p < n) {
        const fl = u[d.p++]
        let key
        if (ids) {
          const kl = d.varint()
          d.p += kl // the key's text: not needed
          d.varint() // the version
          key = d.varint() // the slot
          if (mr !== null && (mf[key >>> 5] & (1 << (key & 31))) !== 0) {
            mf[key >>> 5] &= ~(1 << (key & 31))
            mr[key] = undefined
            drops++
          }
        } else {
          key = d.str(d.varint())
          d.varint()
        }
        records++
        if (fl & N_SAME) continue
        let pa = -1
        let pl = 0
        if (fl & N_PREV) {
          pl = d.varint()
          pa = d.p
          d.p += pl
        }
        const op = fl & N_OP
        let ra = -1
        let rl = 0
        if (op !== 2) {
          rl = d.varint()
          ra = d.p
          d.p += rl
        }
        changes++
        if (changes === this.plantSkip) continue // the check's planted mistake: data is not told of one row
        const prior = pending.get(key)
        if (prior === undefined) {
          pending.set(key, new Change(OPS[op], key, this, gen, ra, rl, pa, pl, null))
          continue
        }
        // A second change to one row in one commit: data's own rules
        // (kernel/node.ts recordUpdate and applyRemove).
        if (op === 2) {
          if (prior.op === 'add') pending.delete(key)
          else pending.set(key, new Change('remove', key, this, gen, -1, 0, -1, 0, prior))
        } else if (prior.op === 'add') {
          pending.set(key, new Change('add', key, this, gen, ra, rl, -1, 0, null))
        } else {
          pending.set(key, new Change('update', key, this, gen, ra, rl, -1, 0, prior))
        }
      }
      if (changes > 0) src.runtime.written(src)
    })
    this.live -= drops
    this.drops += drops
    this.told += records
    return records
  }
}

// A source of data's whose rows are held as bytes by the addon.
export function install(D, addon, opts) {
  const h = D.$({})
  const node = h[D.node]
  node.store = new BytesStore(addon, opts)
  return { h, node, store: node.store }
}
