// The backing seam: data's store, held as bytes in Rust, with the ways this
// probe tries to make reads and served views cheaper.
//
// Copied from probes/p4-rust-judge/backing.mjs (by way of probes/p4-perf/main,
// whose lean notices are left out here). With no option set it is the
// baseline's: a read by key crosses into Rust and makes the row from bytes,
// and telling data makes a change record whose row and prev are made from the
// notice bytes when first read. The options (`opts`):
//
//   cache: 'none'   no cache (the baseline as P4-rust-judge read it)
//          'key'    a Map from key to made row, dropped when the row changes
//                   (P4-bytes's cache, COMPACT O1)
//          'id'     way 1: made rows kept by the row's slot (its number id in
//                   Rust's store) in an array, kept right by version: each
//                   kept row carries the version it was made at, and data's
//                   known version of every slot is a column in JavaScript.
//                   A read by key crosses once; Rust finds the slot and copies
//                   no bytes when JavaScript already holds that version. A
//                   change record's prev comes from the kept row when it is
//                   the version data knew, and the row a change record makes
//                   is kept (write-through). `cap` bounds the rows kept
//                   (first in, first out).
//   make:  'full'   P4's lean decoder makes the whole row (the baseline)
//          'shape'  way 4b: the decoder that knows the row's shape
//          'proj'   way 2: only the fields in `fields` are made; every read
//                   and change record gives that projection (only for
//                   listeners that read just those fields)
//          'lazy'   way 3: a lazy row that owns its bytes as a one-byte
//                   string and makes a field when it is first read
//          'proxy'  way 3 behind a Proxy (Object.keys and spread see fields)
//   rustProj        with make 'proj' and one field, a read by key asks Rust
//                   for that field's bytes alone (getField), not the row's
//   keys            each row's key is made as a string once and kept by its
//                   slot (notices carry the slot), so every change record and
//                   every view's table gets the same string for one row: its
//                   hash is made once and two keys compare by identity
//   ids             data keys rows by slot number, not by text, as form A-R
//                   keys its object rows by number id: a change record's key
//                   is the slot, every view's table is keyed by numbers, and
//                   a read by number finds the row by slot (the text key is
//                   Rust's; a reader with a text key asks for the slot)
//   bound           a read by key crosses with one number: the key's, the
//                   output's and the results' buffers are bound once (cache
//                   'id' always binds, with its column of kept versions)
//
// Rust never makes a JavaScript row, runs a view or runs app code in any of
// them: it finds rows, compares versions and copies bytes.

import { In, Out } from './codec.mjs'
import { Lazy, Shaped, projector } from './make.mjs'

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
  constructor(op, key, store, gen, rowAt, rowLen, prevAt, prevLen, prevOf, slot, ver, kept) {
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
    this.slot = slot // the row's slot (cache 'id'), or -1
    this.ver = ver // the version this change gives the row
    this.r = UNSET
    this.p = kept // cache 'id': the kept row data knew before, when it was kept; else UNSET
  }

  get row() {
    if (this.r === UNSET) this.r = this.s.madeRow(this)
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
    this.cacheKind = opts.cache ?? 'none'
    this.caching = this.cacheKind === 'key'
    this.cache = new Map() // key -> made row, until the row changes
    this.vcache = new Map() // key -> its version as data knows it, until it changes
    this.kb = new Uint8Array(1 << 16)
    this.vb = new Uint8Array(1 << 20)
    this.fb = new Uint8Array(64) // a field's name, for getField
    this.enc = new Out(1 << 20)
    this.res = new Float64Array(2)
    this.vres = new Float64Array(2)
    this.lastKey = undefined
    this.lastSlot = -1
    // How rows are made.
    this.makeKind = opts.make ?? 'full'
    this.fields = opts.fields ?? ['n']
    this.rustProj = !!opts.rustProj && this.makeKind === 'proj' && this.fields.length === 1
    if (this.rustProj) this.fbn = ENC.encodeInto(this.fields[0], this.fb).written
    this.project = this.makeKind === 'proj' ? projector(this.fields) : null
    this.vin = this.newDecoder(this.vb)
    this.lz = this.makeKind === 'lazy' || this.makeKind === 'proxy' ? new Lazy(this.vb, this.makeKind === 'proxy') : null
    // Cache 'id': by slot.
    const rows = opts.rows ?? 0
    this.byId = this.cacheKind === 'id'
    this.cap = opts.cap ?? rows
    if (this.byId) {
      this.rows = new Array(rows).fill(undefined) // made rows by slot
      this.held = new Float64Array(rows).fill(-1) // the version each kept row was made at
      this.ver = new Float64Array(rows) // data's known version of each slot
      this.ring = new Int32Array(Math.max(1, this.cap)) // slots in the order they were kept
      this.head = 0
      this.count = 0
    }
    // Keys kept by slot.
    this.keyed = !!opts.keys
    if (this.keyed) this.keyOf = new Array(rows).fill(undefined)
    this.ids = !!opts.ids
    this.slotNotices = this.byId || this.keyed || this.ids
    // Bound buffers: a read crosses with one number (the key's length), not
    // four typed arrays. Cache 'id' always binds; `bound` binds for the rest.
    this.bound = this.byId || !!opts.bound
    if (this.bound) addon.bind(this.kb, this.vb, this.vres, this.byId ? this.held : new Float64Array(1))
    this.hits = 0
    this.prevKept = 0
    // The notices of the commit being told, and a decoder for made rows.
    this.gen = 0
    this.nb = null
    this.nin = null
    this.min = null
    this.nlz = null
    this.told = 0
    this.made_ = 0
    // The check's planted mistakes: one change a commit not told (plantSkip);
    // a kept row used as prev whatever its version (plantStale); the key
    // cache never dropped when a row changes (plantNoDrop).
    this.plantSkip = 0
    this.plantStale = false
    this.plantNoDrop = false
  }

  newDecoder(u8) {
    return this.makeKind === 'shape' ? new Shaped(u8) : new In(u8)
  }

  // A row made from n bytes at p of the decoder d's buffer (lz for lazy).
  makeAt(d, lz, p, n) {
    this.made_++
    switch (this.makeKind) {
      case 'lazy':
      case 'proxy':
        return lz.make(p, n)
      case 'proj':
        d.p = p
        return this.project(d)
      default:
        d.p = p
        return d.value()
    }
  }

  // A key's bytes in this.kb; returns its length.
  keyBytes(key) {
    if (typeof key !== 'string') throw new Error(`p4-perf-reads: the byte store holds text keys only, not ${typeof key}`)
    const n = key.length
    const b = this.kb
    for (let i = 0; i < n; i++) {
      const c = key.charCodeAt(i)
      if (c >= 0x80) return ENC.encodeInto(key, b).written
      b[i] = c
    }
    return n
  }

  // Cache 'id': keep a made row for its slot, at a version.
  keep(slot, row, ver) {
    if (this.held[slot] < 0) {
      if (this.count === this.cap) {
        const old = this.ring[this.head]
        this.rows[old] = undefined
        this.held[old] = -1
      } else this.count++
      this.ring[this.head] = slot
      this.head = this.head + 1 === this.cap ? 0 : this.head + 1
    }
    this.rows[slot] = row
    this.held[slot] = ver
  }

  // ── reads ─────────────────────────────────────────────────────────────────

  get size() {
    return this.a.size()
  }

  has(key) {
    if (typeof key === 'number') return this.a.rowAt(key, this.vb) >= 0
    if (this.cache.has(key)) return true
    return this.a.slotOf(this.kb, this.keyBytes(key)) >= 0
  }

  // A read by key.
  get(key) {
    if (typeof key === 'number') return this.getSlot(key)
    if (this.byId) return this.getById(key)
    const c = this.cache.get(key)
    if (c !== undefined) return c
    let row
    if (this.rustProj) {
      const n = this.a.getField(this.kb, this.keyBytes(key), this.fb, this.fbn, this.vb, this.vres)
      if (n === -1) return undefined
      this.made_++
      if (n === -2) row = { [this.fields[0]]: undefined }
      else {
        this.vin.p = 0
        row = { [this.fields[0]]: this.vin.value() }
      }
    } else {
      const n = this.bound ? this.a.getb(this.keyBytes(key), 0) : this.a.get(this.kb, this.keyBytes(key), this.vb, this.vres)
      if (n < 0) return undefined
      row = this.makeAt(this.vin, this.lz, 0, n)
    }
    if (this.caching) {
      this.cache.set(key, row)
      this.vcache.set(key, this.vres[0])
    } else this.vlast = this.vres[0]
    return row
  }

  // Way 1: one crossing finds the slot; Rust copies no bytes when the kept
  // row is the version data knows.
  getById(key) {
    const r = this.vres
    const n = this.a.getb(this.keyBytes(key), 1)
    if (n === -3) {
      this.hits++
      return this.rows[r[1]]
    }
    if (n < 0) {
      if (n === -2) throw new Error('p4-perf-reads: the slot column is too short')
      return undefined
    }
    const row = this.makeAt(this.vin, this.lz, 0, n)
    this.keep(r[1], row, r[0])
    return row
  }

  // Way 1: a read by slot, when the reader holds it: no crossing when kept.
  getSlot(slot) {
    if (this.byId && this.held[slot] === this.ver[slot]) {
      this.hits++
      return this.rows[slot]
    }
    const n = this.a.rowAt(slot, this.vb)
    if (n < 0) return undefined
    const row = this.makeAt(this.vin, this.lz, 0, n)
    if (this.byId) this.keep(slot, row, this.ver[slot])
    return row
  }

  // A row's version as data knows it: kept from the read that made the row.
  verOf(key) {
    if (this.byId) {
      const s = this.a.slotOf(this.kb, this.keyBytes(key))
      return s < 0 ? undefined : this.ver[s]
    }
    const v = this.vcache.get(key)
    if (v !== undefined) return v
    if (!this.caching) return this.vlast
    const n = this.a.get(this.kb, this.keyBytes(key), this.vb, this.vres)
    if (n < 0) return undefined
    this.vcache.set(key, this.vres[0])
    return this.vres[0]
  }

  // A whole row, skipping every cache and way (the check's own reads).
  read(key) {
    const n = this.a.get(this.kb, this.keyBytes(key), this.vb, this.vres)
    if (n < 0) return undefined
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
    if (this.byId) return this.getSlot(slot)
    const n = this.a.rowAt(slot, this.vb)
    if (n < 0) return undefined
    return this.makeAt(this.vin, this.lz, 0, n)
  }

  // A full pass, in slot order (which is the order keys first came). Rows are
  // made the way reads make them.
  each(fn) {
    const buf = new Uint8Array(1 << 20)
    const d = this.newDecoder(buf)
    const lz = this.lz !== null ? new Lazy(buf, this.makeKind === 'proxy') : null
    const res = this.res
    const keyed = this.keyed
    let start = 0
    for (;;) {
      const n = keyed || this.ids ? this.a.dump(start, buf, res, 1) : this.a.dump(start, buf, res)
      const next = res[1]
      d.p = 0
      while (d.p < n) {
        let k
        if (this.ids) {
          k = d.varint()
          const kl = d.varint()
          d.p += kl
        } else if (keyed) {
          const slot = d.varint()
          const kl = d.varint()
          k = this.keyOf[slot]
          if (k === undefined) k = this.keyOf[slot] = d.str(kl)
          else d.p += kl
        } else k = d.str(d.varint())
        const len = d.varint()
        const at = d.p
        const row = this.makeAt(d, lz, at, len)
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
    throw new Error('p4-perf-reads: data writes through the log only in this probe')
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
    throw new Error('p4-perf-reads: data removes through the log only in this probe')
  }

  mintKey() {
    throw new Error('p4-perf-reads: the byte store is keyed by text; it mints no keys')
  }

  promote() {}
  materializeKeys() {}
  compact() {}

  // ── telling data ──────────────────────────────────────────────────────────

  // A row made from the notice bytes of the commit being told.
  made(gen, at, len) {
    if (gen !== this.gen) throw new Error('p4-perf-reads: a change record read after its commit')
    if (at < 0) return undefined
    return this.makeAt(this.min, this.nlz, at, len)
  }

  // A change record's row; with cache 'id', kept for the next reader.
  madeRow(c) {
    const row = this.made(c.g, c.ra, c.rl)
    if (this.byId && row !== undefined) this.keep(c.slot, row, c.ver)
    return row
  }

  // Tells data which rows changed, as one commit: the n bytes of notices the
  // addon's take filled into nb. onVersion(key, version) hears every applied
  // record, a change data can see or not (the judge's overlay). Returns the
  // records told.
  tell(src, nb, n, onVersion) {
    if (nb !== this.nb) {
      this.nb = nb
      this.nin = new In(nb)
      this.min = this.newDecoder(nb)
      this.nlz = this.lz !== null ? new Lazy(nb, this.makeKind === 'proxy') : null
    }
    const gen = ++this.gen
    const d = this.nin
    const u = nb
    const pending = src.pending
    const cache = this.cache
    const vcache = this.vcache
    const flush = cache.size > 0 || vcache.size > 0
    const byId = this.byId
    const keyed = this.keyed
    const keyOf = this.keyOf
    const slotNotices = this.slotNotices
    const ids = this.ids
    let records = 0
    let changes = 0
    src.runtime.batch(() => {
      d.p = 0
      while (d.p < n) {
        const fl = u[d.p++]
        let key
        let slot = -1
        let ver
        if (slotNotices) {
          const kl = d.varint()
          const kp = d.p
          d.p += kl
          ver = d.varint()
          slot = d.varint()
          if (ids) key = slot
          else if (keyed) {
            key = keyOf[slot]
            if (key === undefined) {
              const e = d.p
              d.p = kp
              key = keyOf[slot] = d.str(kl)
              d.p = e
            }
          } else {
            const e = d.p
            d.p = kp
            key = d.str(kl)
            d.p = e
          }
        } else {
          key = d.str(d.varint())
          ver = d.varint()
        }
        let kept = UNSET
        if (byId) {
          // Kept right by version: the kept row is the one data knew before
          // this record when it was made at that version.
          const was = this.ver[slot]
          if (this.held[slot] === was || (this.plantStale && this.rows[slot] !== undefined)) {
            // Only the version moved (N_SAME): the kept row is still right.
            if (fl & N_SAME) this.held[slot] = ver
            else kept = this.rows[slot]
          }
          this.ver[slot] = ver
        }
        records++
        if (onVersion !== null) onVersion(key, ver)
        if (fl & N_SAME) {
          if (flush) vcache.delete(key)
          continue
        }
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
        if (flush && !this.plantNoDrop) {
          cache.delete(key)
          vcache.delete(key)
        }
        changes++
        if (changes === this.plantSkip) continue // the check's planted mistake: data is not told of one row
        const prior = pending.get(key)
        if (prior === undefined) {
          if (kept !== UNSET) this.prevKept++
          pending.set(key, new Change(OPS[op], key, this, gen, ra, rl, pa, pl, null, slot, ver, kept))
          continue
        }
        // A second change to one row in one commit: data's own rules
        // (kernel/node.ts recordUpdate and applyRemove).
        if (op === 2) {
          if (prior.op === 'add') pending.delete(key)
          else pending.set(key, new Change('remove', key, this, gen, -1, 0, -1, 0, prior, slot, ver, UNSET))
        } else if (prior.op === 'add') {
          pending.set(key, new Change('add', key, this, gen, ra, rl, -1, 0, null, slot, ver, UNSET))
        } else {
          pending.set(key, new Change('update', key, this, gen, ra, rl, -1, 0, prior, slot, ver, UNSET))
        }
      }
      if (changes > 0) src.runtime.written(src)
    })
    this.told += records
    return records
  }

  // Empties every cache (the read benchmark, between passes).
  clearCaches() {
    this.cache.clear()
    this.vcache.clear()
    if (this.byId) {
      this.rows.fill(undefined)
      this.held.fill(-1)
      this.head = 0
      this.count = 0
    }
  }

  // The bytes the kept rows' columns take (cache 'id'), not the rows.
  columnBytes() {
    return (this.byId ? this.rows.length * 8 + this.held.byteLength + this.ver.byteLength + this.ring.byteLength : 0) + (this.keyed ? this.keyOf.length * 8 : 0)
  }
}

// A source of data's whose rows are held as bytes by the addon.
export function install(D, addon, opts) {
  const h = D.$({})
  const node = h[D.node]
  node.store = new BytesStore(addon, opts)
  return { h, node, store: node.store }
}
