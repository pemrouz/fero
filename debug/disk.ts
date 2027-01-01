// A server's folder, read with no server (spec/DISK.md 2.11): which tables it holds, and each
// group's log as its newest `start` names it. Nothing is made, locked or deleted here, and a live
// server is not asked and does not know.
//
// The bytes are SHAPES 6.2, 6.3 and 6.6. Only a row's head is read as the files are walked; a
// batch is read when a line of it is asked for. Files only grow, so a later look goes on from
// where the last one ended, and goes over a group again only when another server took it.
import fs from 'node:fs'
import path from 'node:path'
import { type Batch, HEAD as BATCH_HEAD, openBatch } from '../client/src/codec/batch.ts'
import { crc32, crcUpdate } from '../client/src/codec/crc.ts'
import { Reader, hexOf } from '../client/src/codec/num.ts'
import { type LogRecord, readRecordLoose, recordKind } from '../client/src/codec/record.ts'
import { readText } from '../client/src/codec/text.ts'

/** The bytes of a file's head (SHAPES 6.2), of a segment's (6.6) and of a row's (6.3). */
export const FILE_HEAD = 36
const SEGMENT_HEAD = FILE_HEAD + 9
const ROW_HEAD = 40
/** An entry row's own fields before its batch: its index, term and type. */
const ENTRY_HEAD = 17
const NONE = new Uint8Array(0)
/** What is read of a file at a time. */
const PIECE = 256 * 1024

const ENTRY = 1
const TERM_VOTE = 2
/** A cut's row says nothing the entries after it do not: each takes its place at its index. */
const CUT = 3
/** The type of an entry that holds a batch; 0 is Raft's own empty one. */
const BATCH = 1

/** A whole number of 8 bytes at `at`; each one read here is far below 2^53. */
const u64 = (b: Buffer, at: number): number => b.readUInt32LE(at) + b.readUInt32LE(at + 4) * 0x100000000

/** A folder, or a file in it, that does not read as a server's. */
export class Unreadable extends Error {}

/** The names in `dir`, none when it is not there. */
const list = (dir: string): string[] => {
  try {
    return fs.readdirSync(dir)
  } catch (e) {
    if ((e as NodeJS.ErrnoException).code === 'ENOENT') return []
    throw e
  }
}

/** The file's whole bytes, or null when it is not there: a taker deletes what its own `start` replaced. */
const whole = (file: string): Uint8Array | null => {
  try {
    return fs.readFileSync(file)
  } catch (e) {
    if ((e as NodeJS.ErrnoException).code === 'ENOENT') return null
    throw e
  }
}

/** Lines that count: those of the server start `word`, from chain number `lo` to `hi`. */
interface Range { readonly word: string, readonly lo: number, readonly hi: number }

/** What a group's newest `start` says (DISK 2.4), as far as a reader needs it. */
interface Start { readonly table: string, readonly id: string | null, readonly commit: number, readonly ranges: readonly Range[] }

const word = (r: Reader): string => r.u64().toString(16).padStart(16, '0')

/** The file header of SHAPES 6.2, checked; gives the word of the server start that wrote it. */
export const readHead = (r: Reader, kind: number, version: number, file: string): string => {
  const b = r.take(FILE_HEAD)
  const h = new Reader(b)
  const [magic, k, v] = [h.u32(), h.u8(), h.u16()]
  if (magic !== 0x524546f5 || k !== kind || crc32(b, 0, FILE_HEAD - 4) !== new Reader(b, FILE_HEAD - 4).u32()) throw new Unreadable(`${file} is not the file its name says`)
  if (v !== version) throw new Unreadable(`${file} is of format ${v}, and this reads ${version}: another version of fero wrote it`)
  h.u8()
  return h.u64().toString(16).padStart(16, '0')
}

const readStart = (b: Uint8Array, file: string, upto: number | null): Start => {
  const r = new Reader(b)
  readHead(r, 10, 1, file)
  if (crc32(b, FILE_HEAD, b.length - 4) !== new Reader(b, b.length - 4).u32()) throw new Unreadable(`${file} does not read: its checksum is wrong`)
  const table = readText(r)
  r.take(16)
  const mark = r.u8()
  const id = hexOf(r.take(16))
  r.u64()
  const own = word(r)
  r.take(16)
  const commit = r.u64OrBig()
  if (r.u8() === 1) r.take(32)
  const ranges: Range[] = []
  for (let n = r.u32(); n > 0; n--) ranges.push({ word: word(r), lo: r.u64OrBig(), hi: r.u64OrBig() })
  ranges.push({ word: own, lo: r.u64OrBig(), hi: upto ?? Infinity })
  return { table, id: mark === 0 ? null : id, commit, ranges }
}

/** A hold's line: where its holder's own lines stop, or null while it has not let go (SHAPES 6.1). */
const letGo = (b: Uint8Array | null): number | null => {
  const m = b === null ? null : /^fero-hold 1 [^\n]*\nlet-go \d+ upto=(\d+)\n/.exec(new TextDecoder().decode(b))
  return m === null ? null : Number(m[1])
}

/** The record kind of fero's own records (SHAPES 8), which sit in any group's log and no client is ever sent. */
const SYSTEM = 4

/** A batch as the log holds it. fero's own records are stepped over by name: `skipped`, with their kind. */
export const batchOf = (entry: Uint8Array): Batch => {
  const { head, count, h } = openBatch(entry)
  const records: LogRecord[] = []
  for (let i = 0; i < count; i++) {
    const at = h.at
    const tail = h.take(h.varint())
    if (recordKind(tail[0] as number) === SYSTEM) records.push({ seq: 0, more: NONE, body: { kind: 'skipped', code: SYSTEM, bits: 0 }, tail })
    else {
      h.at = at
      records.push(readRecordLoose(h))
    }
  }
  return { head, records }
}

/**
 * What is kept of an entry's row: its chain number, its kind, its body's place and length, its index
 * and its count of records. And of a term and vote row: its chain number, its kind, the vote's low
 * and high halves, the commit and the term.
 */
const WIDTH = 6
type Row = [chain: number, kind: number, at: number, len: number, one: number, two: number]

/**
 * One file of a server start's log, walked once: each group's rows, by their place. The file is
 * made at full size, so what is not written yet reads as zeros, and a row half written fails its
 * check: the walk ends there, and the next look goes on from it.
 */
class Segment {
  readonly file: string
  readonly first: number
  /** `WIDTH` numbers a row, in the chain's order. */
  readonly rows = new Map<string, number[]>()
  /** The chain number of the next row, which is not read yet. */
  next: number
  #fd: number | null = null
  #at = 0

  constructor(file: string, first: number) {
    this.file = file
    this.first = first
    this.next = first
  }

  /** Walks on to where the whole rows end. */
  more(): void {
    const fd = this.#open()
    const buf = Buffer.allocUnsafe(PIECE)
    let [from, held] = [this.#at, 0]
    if (this.#at === 0) {
      held = fs.readSync(fd, buf, 0, PIECE, 0)
      if (held < SEGMENT_HEAD) return
      const r = new Reader(buf, 0, held)
      readHead(r, 2, 3, this.file)
      if (r.u64OrBig() !== this.first) throw new Unreadable(`${this.file} begins at another line than its name says`)
      this.#at = SEGMENT_HEAD
    }
    for (;;) {
      // A row's head, an entry's own fields and its batch's head are all the walk needs of it.
      if (this.#at + ROW_HEAD + ENTRY_HEAD + BATCH_HEAD > from + held) {
        from = this.#at
        held = fs.readSync(fd, buf, 0, PIECE, from)
      }
      const len = this.#row(buf, this.#at - from, held)
      if (len === 0) return
      this.#at += len
      this.next++
    }
  }

  /** Takes the row at `i` of `b`, whose bytes end at `end`, and gives its length: 0 when no whole row is there. */
  #row(b: Buffer, i: number, end: number): number {
    if (end - i < ROW_HEAD) return 0
    const kind = b[i] as number
    const len = b.readUInt32LE(i + 4)
    if (kind < ENTRY || kind > CUT || u64(b, i + 8) !== this.next) return 0
    const body = i + ROW_HEAD
    const type = b[body + 16] as number
    const covered = kind === ENTRY && type <= BATCH ? ENTRY_HEAD : len
    if (covered > len || body + covered > end || crcUpdate(crc32(b, i, i + ROW_HEAD - 4), b, body, body + covered) !== b.readUInt32LE(body - 4)) return 0
    const group = b.toString('latin1', i + 16, i + 34)
    let rows = this.rows.get(group)
    if (rows === undefined) this.rows.set(group, rows = [])
    if (kind === ENTRY) rows.push(this.next, kind, this.#at + ROW_HEAD, len, u64(b, body), type === BATCH ? b.readUInt32LE(body + ENTRY_HEAD + BATCH_HEAD - 4) : 0)
    if (kind === TERM_VOTE) rows.push(this.next, kind, b.readUInt32LE(body + 8), b.readUInt32LE(body + 12), u64(b, body + 16), u64(b, body))
    return ROW_HEAD + len
  }

  /** The bytes of the batch in the entry row whose body is `len` bytes at `at`. */
  bytes(at: number, len: number): Buffer {
    const b = Buffer.allocUnsafe(len - ENTRY_HEAD)
    if (fs.readSync(this.#open(), b, 0, b.length, at + ENTRY_HEAD) !== b.length) throw new Unreadable(`${this.file} ends inside a row`)
    return b
  }

  #open(): number { return this.#fd ??= fs.openSync(this.file, 'r') }

  close(): void {
    if (this.#fd !== null) fs.closeSync(this.#fd)
    this.#fd = null
  }
}

/** One group's log in one folder: each entry its copy holds, by its index, and how far a commit covers them. */
export class Copy {
  readonly table: string
  readonly group: number
  /** The index of its first entry here; 0 while it has none. */
  first = 0
  /** The last index a commit covers, as this folder knows it. A later entry may still be cut. */
  commit = 0
  /** The peer it voted for in each term, by its peer id; 0 for none. */
  readonly votes = new Map<number, bigint>()
  /** The files its entries are in; then, by entry from `first`, which of them, where its body is, its length, and its count of records. */
  readonly #segs: Segment[] = []
  readonly #seg: number[] = []
  readonly #at: number[] = []
  readonly #len: number[] = []
  readonly #count: number[] = []

  constructor(table: string, group: number) {
    this.table = table
    this.group = group
  }

  /** The index of its last entry a commit covers; 0 with none. */
  get last(): number { return Math.max(0, Math.min(this.commit, this.first + this.#at.length - 1)) }

  /** How many records the entry at `index` holds: 0 for one of Raft's own, and one not here. */
  count(index: number): number { return this.#count[index - this.first] ?? 0 }

  /** The bytes of the batch at `index`, which holds records (`batchOf`). */
  bytes(index: number): Buffer {
    const i = index - this.first
    return (this.#segs[this.#seg[i] as number] as Segment).bytes(this.#at[i] as number, this.#len[i] as number)
  }

  /** Begins again: another `start` says which lines count. */
  clear(commit: number): void {
    this.first = 0
    this.commit = commit
    this.votes.clear()
    for (const list of [this.#segs, this.#seg, this.#at, this.#len, this.#count]) list.length = 0
  }

  /** Takes one row of `seg`, as a restore does (SHELL 2.5). */
  take(seg: Segment, [, kind, at, len, one, count]: Row): void {
    if (kind === TERM_VOTE) {
      this.commit = Math.max(this.commit, one)
      this.votes.set(count, (BigInt(len) << 32n) | BigInt(at))
      return
    }
    // An entry at an index already held takes its place, and the later ones go.
    if (this.first === 0) this.first = one
    const n = one - this.first
    if (n < 0 || n > this.#at.length) throw new Unreadable(`${seg.file} gives ${this.table}/${this.group} entry ${one} after entry ${this.first + this.#at.length - 1}`)
    for (const list of [this.#seg, this.#at, this.#len, this.#count]) list.length = n
    if (this.#segs.at(-1) !== seg) this.#segs.push(seg)
    this.#seg.push(this.#segs.length - 1)
    this.#at.push(at)
    this.#len.push(len)
    this.#count.push(count)
  }
}

/** A copy as it is read on: what its `start` names, and the place reached in it. */
interface Reading { readonly copy: Copy, hold: number, start: Start, key: string, range: number, chain: number }

const WORD = /^([0-9a-f]{16})-(\d+)$/
/** How long a start's record may go untouched before its server is over, in ms (SHELL 2.1, `lease_ns`). */
const LEASE = 10_000

/** The newest number among `names` of the form `hold-<n>` or `start-<n>-<word>`, and its name. */
const newest = (names: readonly string[], re: RegExp): { n: number, name: string } | null => {
  let best: { n: number, name: string } | null = null
  for (const name of names) {
    const m = re.exec(name)
    if (m !== null && (best === null || Number(m[1]) > best.n)) best = { n: Number(m[1]), name }
  }
  return best
}

/** One server's folder. `more()` reads it, and reads on. */
export class Folder {
  readonly root: string
  /** The root's id, in hex: by it the other servers know this one (SHAPES 7.3 field 7). */
  readonly id: string
  readonly #readings = new Map<string, Reading>()
  /** Each server start's files, in the order of their lines. */
  readonly #log = new Map<string, Segment[]>()

  constructor(root: string) {
    this.root = root
    const id = whole(path.join(root, 'data', '#id'))
    if (id === null) throw new Unreadable(`${root} is no server's folder: it has no data/#id`)
    this.id = hexOf(id)
  }

  /** Its copies, one a group, in the order of their tables' names. */
  get copies(): readonly Copy[] { return [...this.#readings.values()].map((r) => r.copy) }

  /** The id of a table it holds a copy of, in hex. */
  idOf(table: string): string | null {
    for (const r of this.#readings.values()) if (r.start.table === table) return r.start.id
    return null
  }

  /** The name of the table whose id is `id`, in hex; null for one it holds no copy of. */
  tableOf(id: string): string | null {
    for (const r of this.#readings.values()) if (r.start.id === id) return r.start.table
    return null
  }

  /** Reads what is new since the last look. */
  more(): void {
    // A take while this reads makes another `start` say which lines count: then it is read again.
    for (;;) {
      const tops = this.#tops()
      for (const [at, hold] of tops) this.#begin(at, hold)
      this.#segments()
      for (const r of this.#readings.values()) this.#read(r)
      const now = this.#tops()
      if (now.size === tops.size && [...tops].every(([at, hold]) => now.get(at) === hold)) return
    }
  }

  /** Each group's highest hold, by the group's folder. */
  #tops(): Map<string, number> {
    const data = path.join(this.root, 'data')
    const tops = new Map<string, number>()
    for (const t of list(data).filter((n) => !n.startsWith('#')).sort()) {
      for (const g of list(path.join(data, t)).filter((n) => /^\d+$/.test(n)).sort((a, b) => Number(a) - Number(b))) {
        const top = newest(list(path.join(data, t, g)), /^hold-(\d+)$/)
        if (top !== null) tops.set(path.join(t, g), top.n)
      }
    }
    return tops
  }

  /** Reads the newest `start` of the group in `at`, when a hold since the last look may have written one, or let go. */
  #begin(at: string, hold: number): void {
    const was = this.#readings.get(at)
    if (was !== undefined && was.hold === hold && was.start.ranges.at(-1)?.hi !== Infinity) return
    const dir = path.join(this.root, 'data', at)
    const found = newest(list(dir), /^start-(\d+)-[0-9a-f]{16}$/)
    if (found === null) return
    const bytes = whole(path.join(dir, found.name))
    if (bytes === null) return
    const start = readStart(bytes, path.join(dir, found.name), letGo(whole(path.join(dir, `hold-${found.n}`))))
    const g = Number(path.basename(at))
    const id = start.id ?? this.#readings.get(path.join(path.dirname(at), '0'))?.start.id ?? null
    if (id === null) return
    const key = `${Buffer.from(id, 'hex').toString('latin1')}${String.fromCharCode(g & 255, g >> 8)}`
    // A save writes the same hold's `start` again with the same lines: the place reached stands.
    const same = was !== undefined && was.start.ranges.length === start.ranges.length && was.start.ranges.every((r, i) => {
      const s = start.ranges[i] as Range
      return r.word === s.word && r.lo === s.lo && (r.hi === s.hi || r.hi === Infinity)
    })
    if (same) {
      was.hold = hold
      was.start = start
      return
    }
    const copy = was?.copy ?? new Copy(start.table, g)
    copy.clear(start.commit)
    this.#readings.set(at, { copy, hold, start, key, range: 0, chain: 0 })
  }

  /** Lists the log's files and walks on in each that may have grown and that some group's lines are in. */
  #segments(): void {
    const dir = path.join(this.root, 'data', '#log')
    const words = new Set([...this.#readings.values()].flatMap((r) => r.start.ranges.map((x) => x.word)))
    for (const name of list(dir)) {
      const m = WORD.exec(name)
      if (m === null || !words.has(m[1] as string)) continue
      let files = this.#log.get(m[1] as string)
      if (files === undefined) this.#log.set(m[1] as string, files = [])
      const first = Number(m[2])
      if (!files.some((f) => f.first === first)) files.push(new Segment(path.join(dir, name), first))
    }
    for (const files of this.#log.values()) {
      files.sort((a, b) => a.first - b.first)
      files.forEach((f, i) => { if (f.next !== files[i + 1]?.first) f.more() })
    }
  }

  /** Gives the copy the rows that count and that it has not taken, in the order of the holds. */
  #read(r: Reading): void {
    const { ranges } = r.start
    for (;;) {
      const at = ranges[r.range] as Range
      const files = this.#log.get(at.word) ?? []
      const from = Math.max(at.lo, r.chain + 1)
      let next = from
      for (const f of files) {
        if (f.next <= from && f !== files.at(-1)) continue
        if (f.first > at.hi) break
        if (f.first > next) throw new Unreadable(`lines ${next} to ${f.first - 1} of ${path.join(this.root, 'data', '#log', at.word)} are not there, and ${r.copy.table}/${r.copy.group} stands on them`)
        const rows = f.rows.get(r.key) ?? []
        for (let i = placeOf(rows, from); i < rows.length && (rows[i] as number) <= at.hi; i += WIDTH) {
          r.copy.take(f, rows.slice(i, i + WIDTH) as Row)
        }
        next = Math.max(next, f.next)
      }
      r.chain = Math.min(next - 1, at.hi)
      if (r.range === ranges.length - 1) return
      if (r.chain < at.hi) throw new Unreadable(`line ${next} of ${path.join(this.root, 'data', '#log', at.word)} does not read, and ${r.copy.table}/${r.copy.group} stands on it`)
      r.range++
      r.chain = 0
    }
  }

  /** Whether the server that began at `made`, its folder's name in `runs/`, still runs: it touches its start's record each second, and takes it away as it stops. */
  isUp(made: string): boolean {
    const dir = path.join(this.root, 'data', '#log')
    for (const name of list(dir).filter((n) => /^[0-9a-f]{16}$/.test(n))) {
      const record = whole(path.join(dir, name))
      if (record !== null && Buffer.from(record).toString().includes(` made=${made} `)) return Date.now() - (fs.statSync(path.join(dir, name), { throwIfNoEntry: false })?.mtimeMs ?? 0) < LEASE
    }
    return false
  }

  close(): void { for (const files of this.#log.values()) for (const f of files) f.close() }
}

/** The peer id Raft knows a root by, from its id in hex: FNV-1a 64 over its bytes (SHAPES 2). */
export const peerOf = (id: string): bigint =>
  Buffer.from(id, 'hex').reduce((h, b) => BigInt.asUintN(64, (h ^ BigInt(b)) * 0x100000001b3n), 0xcbf29ce484222325n)

/** Where the first row at or past chain number `from` is in `rows`. */
const placeOf = (rows: readonly number[], from: number): number => {
  let [lo, hi] = [0, rows.length / WIDTH]
  while (lo < hi) {
    const mid = (lo + hi) >> 1
    if ((rows[mid * WIDTH] as number) < from) lo = mid + 1
    else hi = mid
  }
  return lo * WIDTH
}
