// The backing seam: data's store, held as bytes in Rust.
//
// Copied from probes/p4-bytes/backing.mjs. Changed here: a read by key also
// gives the row's version as data knows it (the addon's `get` fills it), kept
// beside the made row until the row changes, so a method judged in
// JavaScript can read the row and its version (`verOf`); telling data drops
// a kept version when only the version moved.
//
// data 4 keeps a source's rows in one store (kernel/store.ts), and its
// SourceNode reads and writes the rows only through that store's methods.
// V5-21 item 3 places a compact store there, as a second backing behind
// data's own store, so every operator still runs. data 4 has no switch for
// it, so the probe swaps the store of one SourceNode for a BytesStore: the
// same methods, with the rows in the addon. data's own files are not
// changed. (data 4's SourceBacking and mount() are not this seam: mount()
// copies every row of a backing into a source of objects, so the rows would
// be held twice.)
//
// Two things data 4 has no call for, and the probe adds here:
// - tell(): the addon applied committed records itself; data is told which
//   rows changed, as one commit, with change records whose rows are made
//   from bytes only when an operator or a sink reads them.
// - a cache of made rows (COMPACT O1): a row read by key is made once and
//   kept until it changes, so a second read is a Map lookup.

import { In, Out } from './codec.mjs'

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
  constructor(op, key, store, gen, rowAt, prevAt, prevOf) {
    this.op = op
    this.key = key
    this.path = EMPTY // a whole-row change: the notice does not say which field
    this.s = store
    this.g = gen
    this.ra = rowAt
    this.pa = prevAt
    this.po = prevOf // an earlier change in the same commit whose prev this one keeps
    this.r = UNSET
    this.p = UNSET
  }

  get row() {
    if (this.r === UNSET) this.r = this.s.made(this.g, this.ra)
    return this.r
  }

  get prev() {
    if (this.p === UNSET) this.p = this.po !== null ? this.po.prev : this.s.made(this.g, this.pa)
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
    this.caching = opts.cache !== false
    this.cache = new Map() // key -> made row, until the row changes
    this.vcache = new Map() // key -> its version as data knows it, until it changes
    this.kb = new Uint8Array(1 << 16)
    this.vb = new Uint8Array(1 << 20)
    this.vin = new In(this.vb)
    this.enc = new Out(1 << 20)
    this.res = new Float64Array(2)
    this.vres = new Float64Array(1)
    this.lastKey = undefined
    this.lastSlot = -1
    // The notices of the commit being told, and a decoder for made rows.
    this.gen = 0
    this.nb = null
    this.nin = null
    this.min = null
    this.told = 0
    this.made_ = 0
    this.plantSkip = 0
  }

  // A key's bytes in this.kb; returns its length.
  keyBytes(key) {
    if (typeof key !== 'string') throw new Error(`p4-rust-judge: the byte store holds text keys only, not ${typeof key}`)
    const n = key.length
    const b = this.kb
    for (let i = 0; i < n; i++) {
      const c = key.charCodeAt(i)
      if (c >= 0x80) return ENC.encodeInto(key, b).written
      b[i] = c
    }
    return n
  }

  // ── reads ─────────────────────────────────────────────────────────────────

  get size() {
    return this.a.size()
  }

  has(key) {
    if (this.cache.has(key)) return true
    return this.a.slotOf(this.kb, this.keyBytes(key)) >= 0
  }

  // A read by key: the cache, else one crossing and a row made from bytes.
  get(key) {
    const c = this.cache.get(key)
    if (c !== undefined) return c
    const n = this.a.get(this.kb, this.keyBytes(key), this.vb, this.vres)
    if (n < 0) return undefined
    this.vin.p = 0
    const row = this.vin.value()
    if (this.caching) {
      this.cache.set(key, row)
      this.vcache.set(key, this.vres[0])
    } else this.vlast = this.vres[0]
    return row
  }

  // A row's version as data knows it: kept from the read that made the row.
  verOf(key) {
    const v = this.vcache.get(key)
    if (v !== undefined) return v
    if (!this.caching) return this.vlast
    const n = this.a.get(this.kb, this.keyBytes(key), this.vb, this.vres)
    if (n < 0) return undefined
    this.vcache.set(key, this.vres[0])
    return this.vres[0]
  }

  // A read that skips the cache (the check's own reads).
  read(key) {
    const n = this.a.get(this.kb, this.keyBytes(key), this.vb, this.vres)
    if (n < 0) return undefined
    this.vin.p = 0
    return this.vin.value()
  }

  slotOf(key) {
    const s = this.a.slotOf(this.kb, this.keyBytes(key))
    this.lastKey = key
    this.lastSlot = s
    return s < 0 ? undefined : s
  }

  rowAt(slot) {
    if (slot === this.lastSlot) return this.get(this.lastKey)
    const n = this.a.rowAt(slot, this.vb)
    if (n < 0) return undefined
    this.vin.p = 0
    return this.vin.value()
  }

  // A full pass, in slot order (which is the order keys first came).
  each(fn) {
    const buf = new Uint8Array(1 << 20)
    const d = new In(buf)
    let start = 0
    for (;;) {
      const n = this.a.dump(start, buf, this.res)
      const next = this.res[1]
      d.p = 0
      while (d.p < n) {
        const k = d.str(d.varint())
        d.varint() // the value's length; the value reads itself
        fn(k, d.value())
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

  putRow(key, row) {
    const k = this.keyBytes(key)
    const e = this.enc
    e.u8.set(this.kb.subarray(0, k), 0)
    e.p = k
    e.value(row)
    throw new Error('p4-rust-judge: data writes through the log only in this probe')
  }

  writeSlot(slot, row) {
    if (slot !== this.lastSlot) throw new Error('p4-rust-judge: writeSlot without its slotOf')
    this.putRow(this.lastKey, row)
  }

  updateLive(key, row) {
    this.putRow(key, row)
  }

  set(key, row) {
    const prev = this.get(key)
    this.putRow(key, row)
    return prev
  }

  del(key) {
    const prev = this.get(key)
    throw new Error('p4-rust-judge: data removes through the log only in this probe')
  }

  mintKey() {
    throw new Error('p4-rust-judge: the byte store is keyed by text; it mints no keys')
  }

  promote() {}
  materializeKeys() {}
  compact() {}

  // ── telling data ──────────────────────────────────────────────────────────

  // A row made from the notice bytes of the commit being told.
  made(gen, at) {
    if (gen !== this.gen) throw new Error('p4-rust-judge: a change record read after its commit')
    if (at < 0) return undefined
    this.made_++
    this.min.p = at
    return this.min.value()
  }

  // Tells data which rows changed, as one commit: the n bytes of notices the
  // addon's take filled into nb. onVersion(key, version) hears every applied
  // record, a change data can see or not (the judge's overlay). Returns the
  // records told.
  tell(src, nb, n, onVersion) {
    if (nb !== this.nb) {
      this.nb = nb
      this.nin = new In(nb)
      this.min = new In(nb)
    }
    const gen = ++this.gen
    const d = this.nin
    const u = nb
    const pending = src.pending
    const cache = this.cache
    const vcache = this.vcache
    const flush = cache.size > 0 || vcache.size > 0
    let records = 0
    let changes = 0
    src.runtime.batch(() => {
      d.p = 0
      while (d.p < n) {
        const fl = u[d.p++]
        const key = d.str(d.varint())
        const ver = d.varint()
        records++
        if (onVersion !== null) onVersion(key, ver)
        if (fl & N_SAME) {
          if (flush) vcache.delete(key)
          continue
        }
        let pa = -1
        if (fl & N_PREV) {
          const len = d.varint()
          pa = d.p
          d.p += len
        }
        const op = fl & N_OP
        let ra = -1
        if (op !== 2) {
          const len = d.varint()
          ra = d.p
          d.p += len
        }
        if (flush) {
          cache.delete(key)
          vcache.delete(key)
        }
        changes++
        if (changes === this.plantSkip) continue // the check's planted mistake: data is not told of one row
        const prior = pending.get(key)
        if (prior === undefined) {
          pending.set(key, new Change(OPS[op], key, this, gen, ra, pa, null))
          continue
        }
        // A second change to one row in one commit: data's own rules
        // (kernel/node.ts recordUpdate and applyRemove).
        if (op === 2) {
          if (prior.op === 'add') pending.delete(key)
          else pending.set(key, new Change('remove', key, this, gen, -1, -1, prior))
        } else if (prior.op === 'add') {
          pending.set(key, new Change('add', key, this, gen, ra, -1, null))
        } else {
          pending.set(key, new Change('update', key, this, gen, ra, -1, prior))
        }
      }
      if (changes > 0) src.runtime.written(src)
    })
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
