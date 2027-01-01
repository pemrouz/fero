// The committed log of the full-stack world at a seed's end, and the plain fold over it (client
// DESIGN 5.1). The world gives each group's batches as server 0's copy applied them
// (`full_log`), read after `finish`, when every copy holds the same rows. Each batch is read
// strictly by the client's codec, but for a system batch (the home group's first entry, a
// group's opening, and growth's placement and group records, spec/HEAL.md 2.3 and 2.4), whose
// records no reader is handed: they are counted and stepped over (`readEntry`). Each record gets its
// group, its place in the group's log, its batch's writer time, its slot (its key's, SHAPES 2)
// and its position: epoch 0, as slice 1 raises no epoch (client DESIGN 2.9), and its slot
// sequence.
//
// The plain fold reads the changes the world's apps make and nothing else: a set or a remove of a
// row, or of a field of it, a deriver's marked ones too. A row's key is one step, or in a resource
// of `GROUPED` two, its room's and its own, the row named `room/row` here. Any other change throws,
// so a later app cannot pass unread.
// "The fold at a place" is each row at its last version at or below its slot's position there.
import { type Batch, EMPTY, readBatch } from '../client/src/codec/batch.ts'
import { crc32 } from '../client/src/codec/crc.ts'
import { Reader, Refused, SAFE_END } from '../client/src/codec/num.ts'
import { type LogRecord, recordKind } from '../client/src/codec/record.ts'
import { slotOfStep } from '../client/src/codec/slot.ts'
import { type Parts } from '../client/src/codec/version.ts'
import { type Place } from '../client/src/codec/cursor.ts'

/** A failure of the log or of the fold over it: the seed is red, `monitor: log: ...`. */
export class LogFault extends Error {}

/** One record of a group's committed log. */
export interface Rec {
  readonly group: number
  /** Its place in its group's log, from 0, in log order. */
  readonly at: number
  /** Its batch's place in its group's log, from 0. */
  readonly batch: number
  /** Its Raft entry's index, and its place in the entry, from 0: what a whole resource's place counts by. */
  readonly index: number
  readonly nth: number
  /** Its batch's writer time, milliseconds since 1970. */
  readonly time: number
  readonly slot: number
  readonly seq: number
  readonly kind: 'change' | 'outcome' | 'mark' | 'skipped'
  /** Its stream and number, for a change, an outcome or a mark; a mark's number is a bigint. */
  readonly stream: bigint | null
  readonly number: number | bigint | null
  /** Its row, for a change or an outcome: its key's steps, each text, and those joined; a room's one step for a write of a room that changed nothing. */
  readonly row: string | null
  readonly rows: readonly string[]
  /** A change's value: the value set, or undefined for a remove; for a field write, the field's. */
  readonly value: unknown
  /** A change's field steps: none for a whole row, one to three for a field write (`churn`, `judge`). */
  readonly path: readonly string[]
  /** An outcome's refusal code, or null. */
  readonly refusal: number | null
  readonly record: LogRecord
}

/** One group's log: its records in order, each batch's writer time and entry index. */
export interface GroupLog {
  readonly resource: string
  readonly group: number
  readonly records: readonly Rec[]
  readonly times: readonly number[]
  readonly indexes: readonly number[]
}

/** A row's version as the fold keeps it: its position, its value after, its record. */
export interface Version { readonly seq: number, readonly value: unknown, readonly rec: Rec }

/** What a place says of a slot: its position, or undefined where it names none. */
export interface PlaceLike { get(slot: number): Parts | undefined }

/** Whether position `a` is past `b`. */
export const past = (a: Parts, b: Parts): boolean => a.epoch > b.epoch || (a.epoch === b.epoch && a.seq > b.seq)

/** The resources whose rows are in groups (spec/GROUPED.md 4, `grouped`). */
export const GROUPED: readonly string[] = ['rooms', 'halls']

/** The partition of a row the fold names: its room, or the row itself. */
export const partOf = (row: string): string => row.split('/', 1)[0] as string

/**
 * A row key's steps as the fold names it, with its field steps: none, or up to three text steps
 * for a field write (`churn`, `judge`), a push's item one below its array's two; a key of another
 * shape throws. `room` is an outcome's,
 * which may be a room's.
 */
const rowOf = (resource: string, rows: readonly (string | number)[], path: readonly (string | number)[], what: string, room = false): { row: string, rows: string[], path: string[] } => {
  const steps = GROUPED.includes(resource) ? 2 : 1
  if ((rows.length !== steps && !(room && rows.length === 1)) || path.length > 3 || [...rows, ...path].some((p) => typeof p !== 'string')) {
    throw new LogFault(`${what}: a key of ${rows.length} row steps and ${path.length} field steps, where the world's apps write a whole row at ${steps} text steps, or a field at most three steps down`)
  }
  return { row: rows.join('/'), rows: rows as string[], path: path as string[] }
}

/**
 * A row after a field write, as `data` 5 makes it (its clause 10, `pathCopy`): the root copied
 * shallowly (an array stays an array, anything else is spread into an object, so a string's
 * characters become its keys and an absent row or a number a clean object), each step between
 * copied the same way or, if it is not an object, made a clean object, and the field set.
 */
export const withField = (row: unknown, path: readonly string[], value: unknown): unknown => {
  if (path.length === 0) return value
  const copy = (v: unknown): Record<string, unknown> => (Array.isArray(v) ? v.slice() : { ...(v as object) }) as Record<string, unknown>
  const root = copy(row)
  let from: unknown = row
  let to = root
  for (const step of path.slice(0, -1)) {
    const cur = from === null || from === undefined ? undefined : (from as Record<string, unknown>)[step]
    const next = cur === null || typeof cur !== 'object' ? {} : copy(cur)
    to[step] = next
    from = cur
    to = next
  }
  to[path[path.length - 1] as string] = value
  return root
}

/** A row after a remove of what is at `path`, as `data` 5 makes it (`pathDelete`): the parents copied, or the row as it is where nothing is there. */
export const lessField = (row: unknown, path: readonly string[]): unknown => {
  const [k, ...rest] = path
  if (k === undefined) return undefined
  if (typeof row !== 'object' || row === null || Array.isArray(row) || !(k in row)) return row
  const { [k]: was, ...others } = row as Record<string, unknown>
  return rest.length === 0 ? others : { ...row, [k]: lessField(was, rest) }
}

/** SHAPES 5.2's record kind 4, a system record (spec/HEAL.md 2.2). */
const KIND_SYSTEM = 4
/** SHAPES 5.3: a batch's checksum, and its head, which ends with the count. */
const CRC_LEN = 4
const HEAD = EMPTY - CRC_LEN

/**
 * One committed batch, read strictly, with its system records counted and stepped over: the log
 * holds them and no reader is handed them (spec/HEAL.md 2.3, "The apply"), so the client's codec
 * refuses them. A batch whose first record is one is read in `readBatch`'s order and must hold
 * them alone, as a system batch does (spec/HEAL.md 2.5); any other is `readBatch`'s.
 */
export const readEntry = (entry: Uint8Array): Batch & { readonly system: number } => {
  if (!firstIsSystem(entry)) return { ...readBatch(entry), system: 0 }
  if (crc32(entry, 0, entry.length - CRC_LEN) !== new Reader(entry, entry.length - CRC_LEN).u32()) throw new Refused('BadCrc')
  const h = new Reader(entry, 4, entry.length - CRC_LEN)
  const resource = h.take(16).slice()
  const group = h.u16()
  const term = h.u64OrBig()
  const base = h.u64OrBig()
  const time = h.u64OrBig()
  if (h.u8() !== 0) throw new Refused('BadEntryKind')
  const count = h.u32()
  for (let i = 0; i < count; i++) {
    if (recordKind(h.take(h.varintOrBig())[0] ?? 0) !== KIND_SYSTEM) throw new Refused('MustUnderstand', 'system records beside others')
  }
  if (!h.done()) throw new Refused('Trailing')
  if (!(term < SAFE_END && base < SAFE_END && time < SAFE_END)) throw new Refused('UnsafeNumber', 'a term, base or time of 2^53 or more')
  return { head: { resource, group, term, base, time }, records: [], system: count }
}

/** Whether a batch of its own length holds a record whose kind byte names a system record. */
const firstIsSystem = (entry: Uint8Array): boolean => {
  if (entry.length < EMPTY || new Reader(entry).u32() !== entry.length) return false
  const r = new Reader(entry, HEAD - 4, entry.length - CRC_LEN)
  try {
    if (r.u32() === 0) return false
    r.varintOrBig()
    return recordKind(r.u8()) === KIND_SYSTEM
  } catch {
    return false
  }
}

/**
 * Reads one group's committed entries from index 1, given one after another, each led by its
 * length, 0 for one of Raft's own with no batch: each batch must read whole, name the
 * resource's id and the group, hold a record, start where the one before ended (the first at
 * offset 1) and have a writer time no earlier than the one before.
 */
export const readLog = (resource: string, id: Uint8Array, group: number, bytes: Uint8Array): GroupLog => {
  const records: Rec[] = []
  const times: number[] = []
  const indexes: number[] = []
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength)
  let next: number | null = null
  for (let at = 0, index = 1; at < bytes.length; index++) {
    if (at + 4 > bytes.length) throw new LogFault(`${resource} group ${group}: ${bytes.length - at} bytes after the last batch`)
    const len = dv.getUint32(at, true)
    if (len === 0) {
      at += 4
      continue
    }
    if (at + len > bytes.length) throw new LogFault(`${resource} group ${group}: a batch of ${len} bytes at ${at} of ${bytes.length}`)
    let b
    try {
      b = readEntry(bytes.subarray(at, at + len))
    } catch (e) {
      throw new LogFault(`${resource} group ${group}: batch ${times.length} does not read: ${e instanceof Error ? e.message : String(e)}`)
    }
    const n = times.length
    if (b.head.group !== group) throw new LogFault(`${resource} group ${group}: batch ${n} names group ${b.head.group}`)
    if (!b.head.resource.every((x, k) => x === id[k])) throw new LogFault(`${resource} group ${group}: batch ${n} names another resource's id`)
    if (b.records.length + b.system === 0) throw new LogFault(`${resource} group ${group}: batch ${n} holds no record`)
    if (b.head.base !== (next ?? 1)) throw new LogFault(`${resource} group ${group}: batch ${n} starts at offset ${b.head.base}, ${next === null ? 'not 1' : `after one that ends at ${next}`}`)
    const before = times[n - 1]
    if (before !== undefined && b.head.time < before) throw new LogFault(`${resource} group ${group}: batch ${n}'s writer time ${b.head.time} is before ${before}`)
    next = b.head.base + b.records.length + b.system
    const batch = times.length
    times.push(b.head.time)
    indexes.push(index)
    for (const [nth, record] of b.records.entries()) records.push(recOf(resource, { group, at: records.length, batch, index, nth, time: b.head.time, seq: record.seq, record }))
    at += len
  }
  return { resource, group, records, times, indexes }
}

/** One record, named for the monitors. */
const recOf = (resource: string, base: Pick<Rec, 'group' | 'at' | 'batch' | 'index' | 'nth' | 'time' | 'seq' | 'record'>): Rec => {
  const what = `${resource} group ${base.group} record ${base.at}`
  const { body } = base.record
  switch (body.kind) {
    case 'change': {
      const c = body.change
      if (c.type === 'insert' || c.at !== null || (c.type === 'update' && c.value === undefined)) {
        throw new LogFault(`${what}: a change of type ${c.type}${c.at === null ? '' : ' at a place'}, which the plain fold does not read`)
      }
      const key = rowOf(resource, c.rows, c.path, what)
      return { ...base, kind: 'change', slot: slotOfStep(key.rows[0] as string), stream: body.numbers.stream, number: body.numbers.number, ...key, value: c.type === 'remove' ? undefined : c.value, refusal: null }
    }
    case 'outcome': {
      const key = rowOf(resource, body.rows, [], what, true)
      const refusal = body.outcome.kind === 'refusal' ? body.outcome.code : null
      return { ...base, kind: 'outcome', slot: slotOfStep(key.rows[0] as string), stream: body.numbers.stream, number: body.numbers.number, ...key, value: undefined, refusal }
    }
    case 'mark':
      return { ...base, kind: 'mark', slot: body.slot, stream: body.numbers.stream, number: body.numbers.number, row: null, rows: [], path: [], value: undefined, refusal: null }
    case 'skipped':
      throw new LogFault(`${what}: a record of kind ${body.code} a reader may skip, which no slice 1 writer makes`)
  }
}

/**
 * The plain fold over one resource's logs: each row's versions in order, and the records of each
 * slot. A row holds the value of its last change, a field write the row before with its field set; a remove leaves it absent.
 */
export class Fold {
  readonly logs: readonly GroupLog[]
  /** Each row's versions, oldest first. */
  readonly rows = new Map<string, Version[]>()
  /** Each slot's records, by slot sequence. */
  readonly bySlot = new Map<number, Rec[]>()

  constructor(logs: readonly GroupLog[]) {
    this.logs = logs
    for (const log of logs) {
      for (const r of log.records) {
        const list = this.bySlot.get(r.slot)
        if (list === undefined) this.bySlot.set(r.slot, [r])
        else {
          const last = list[list.length - 1] as Rec
          if (r.seq <= last.seq) throw new LogFault(`${log.resource} group ${r.group} record ${r.at}: slot ${r.slot} sequence ${r.seq} after ${last.seq}`)
          list.push(r)
        }
        if (r.kind !== 'change') continue
        const row = r.row as string
        const vs = this.rows.get(row)
        // A field write's row is the row before it with the field set.
        const was = vs?.at(-1)?.value
        const value = r.path.length === 0 ? r.value : r.value === undefined ? lessField(was, r.path) : withField(was, r.path, r.value)
        const v = { seq: r.seq, value, rec: r }
        if (vs === undefined) this.rows.set(row, [v])
        else vs.push(v)
      }
    }
  }

  /**
   * What `at` says of each slot: a row's place, its one slot's position; a whole resource's, in
   * each group it names, the slot's last record up to its entry, or in it below its count
   * (spec/LOG.md, "A whole resource's place"), and sequence 0 where there is none.
   */
  placed(at: Place): PlaceLike {
    if ('slot' in at) return { get: (slot) => (slot === at.slot ? at.at : undefined) }
    return {
      get: (slot) => {
        const list = this.bySlot.get(slot) ?? []
        const g = at.find((x) => x.group === (list[0]?.group ?? x.group))
        if (g === undefined) return undefined
        if (g.epoch !== 0) throw new LogFault(`a place of epoch ${g.epoch}, where slice 1 raises no epoch`)
        let [lo, hi] = [0, list.length]
        while (lo < hi) {
          const mid = (lo + hi) >> 1
          const r = list[mid] as Rec
          if (r.index < g.index || (r.index === g.index && (g.count === 0 || r.nth < g.count))) lo = mid + 1
          else hi = mid
        }
        return { epoch: 0, seq: list[lo - 1]?.seq ?? 0 }
      },
    }
  }

  /** The record at a slot's sequence, if the log holds one. */
  at(slot: number, seq: number): Rec | undefined {
    return this.bySlot.get(slot)?.find((r) => r.seq === seq)
  }

  /** A row's last version at or below position `p` in its slot, or undefined for none. */
  rowAt(row: string, p: Parts | undefined): Version | undefined {
    if (p === undefined) return undefined
    if (p.epoch !== 0) throw new LogFault(`a position of epoch ${p.epoch}, where slice 1 raises no epoch`)
    let found: Version | undefined
    for (const v of this.rows.get(row) ?? []) {
      if (v.seq > p.seq) break
      found = v
    }
    return found
  }

  /** The rows held at a place, each with its version: removes leave a row out. */
  rowsAt(place: PlaceLike): Map<string, Version> {
    const out = new Map<string, Version>()
    for (const row of this.rows.keys()) {
      const v = this.rowAt(row, place.get(slotOfStep(partOf(row))))
      if (v !== undefined && v.value !== undefined) out.set(row, v)
    }
    return out
  }

  /** The records of a slot after position `from` and at or below `to`. */
  between(slot: number, from: Parts | undefined, to: Parts | undefined): Rec[] {
    const list = this.bySlot.get(slot) ?? []
    return list.filter((r) => (from === undefined || r.seq > from.seq) && (to !== undefined && r.seq <= to.seq))
  }
}
