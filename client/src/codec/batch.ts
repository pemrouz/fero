// A batch (SHAPES 5.3): the records one leader appends together, encoded once, under one
// checksum. One Raft entry's bytes. The twin of wire's batch.rs.
//
// | # | Field | Bytes |
// |---|---|---|
// | 1 | length | u32: the whole batch's bytes, the checksum's included |
// | 2 | group | 18 bytes: the resource id, 16, then the group number as a u16 |
// | 3 | term | u64 |
// | 5 | base offset | u64: the first record's offset; record i is at base + i |
// | 6 | writer time | u64, milliseconds since 1970 |
// | 7 | entry kind | u8: 0 records, 1 a member change |
// | 8 | count | u32: how many records follow |
// | 9 | records | as SHAPES 5.2, one after another |
// | 10 | checksum | crc over fields 1 to 9 |
//
// **The read** takes one entry's bytes and is strict, by wire's names and in wire's order: the
// length against the entry's and against an empty batch's 55 (BadLength), then the checksum
// (BadCrc), before any other field is trusted; then the head, an entry kind other than 0
// (BadEntryKind: a member change's bytes are open), every record as record.ts reads it, and
// bytes after the counted records (Trailing). The term, base and time are JavaScript numbers,
// and one at 2^53 or more, like a record's slot sequence or a plain stream's number or floor,
// is refused UnsafeNumber once every check wire makes has passed. A batch given holds only
// records that read; nothing is read twice.
//
// **The writer** puts the head, the records and the checksum, and refuses what the read
// refuses. The 1 MB cap is not checked here (SHAPES question 27), nor whether the group, term,
// offset or time are right, which the leader judges.
import { Reader, Writer, Refused, SAFE_END } from './num.ts'
import { crc32 } from './crc.ts'
import { type LogRecord, putRecord, readRecordLoose, checkSafe } from './record.ts'

/** Bytes of a batch's head, fields 1 to 8 (4 + 18 + 8 + 8 + 8 + 1 + 4). */
export const HEAD = 51
/** Bytes of the checksum. */
export const CRC_LEN = 4
/** Bytes of an empty batch. */
export const EMPTY = HEAD + CRC_LEN

export const ENTRY_RECORDS = 0

/** A batch's head fields that its writer gives: 2, 3, 5 and 6. */
export interface Head { resource: Uint8Array, group: number, term: number, base: number, time: number }

/** A batch, read strictly. */
export interface Batch { head: Head, records: LogRecord[] }

const U32_MAX = 0xffffffff

const checkU64 = (v: number, what: string): void => {
  if (!(Number.isInteger(v) && v >= 0)) throw new Refused('Unencodable', `a ${what} of ${v}`)
  if (v >= SAFE_END) throw new Refused('UnsafeNumber', `a ${what} of ${v}`)
}

/** Puts a batch whole: its head, its records and its checksum. A refusal leaves the writer as it was. */
export const putBatch = (w: Writer, head: Head, records: readonly LogRecord[]): void => {
  const start = w.n
  try {
    if (!(head.resource instanceof Uint8Array && head.resource.length === 16)) throw new Refused('Unencodable', 'a resource id that is not 16 bytes')
    if (!(Number.isInteger(head.group) && head.group >= 0 && head.group <= 0xffff)) throw new Refused('Unencodable', `a group of ${head.group}`)
    checkU64(head.term, 'term')
    checkU64(head.base, 'base offset')
    checkU64(head.time, 'writer time')
    if (records.length > U32_MAX) throw new Refused('BadLength')
    w.room(HEAD)
    w.n += HEAD
    for (const rec of records) putRecord(w, rec)
    const len = w.n - start + CRC_LEN
    if (len > U32_MAX) throw new Refused('BadLength')
    // The head's room is inside what is written, so these writes grow nothing.
    const end = w.n
    w.n = start
    w.u32(len)
    w.raw(head.resource)
    w.u16(head.group)
    w.u64n(head.term)
    w.u64n(head.base)
    w.u64n(head.time)
    w.u8(ENTRY_RECORDS)
    w.u32(records.length)
    w.n = end
    w.u32(crc32(w.b, start, end))
  } catch (e) {
    w.n = start
    throw e
  }
}

/** One batch: one entry's bytes, read strictly. */
export const readBatch = (entry: Uint8Array): Batch => {
  const r = new Reader(entry)
  const len = r.u32()
  if (len !== entry.length || len < EMPTY) throw new Refused('BadLength')
  const fields = entry.length - CRC_LEN
  const crc = new Reader(entry, fields).u32()
  if (crc32(entry, 0, fields) !== crc) throw new Refused('BadCrc')
  const h = new Reader(entry, 4, fields)
  const resource = h.take(16).slice()
  const group = h.u16()
  const term = h.u64OrBig()
  const base = h.u64OrBig()
  const time = h.u64OrBig()
  if (h.u8() !== ENTRY_RECORDS) throw new Refused('BadEntryKind')
  const count = h.u32()
  const records: LogRecord[] = []
  // Each record takes two bytes at least, so a count past the bytes left ends in PastEnd.
  for (let i = 0; i < count; i++) records.push(readRecordLoose(h))
  if (!h.done()) throw new Refused('Trailing')
  if (!(term < SAFE_END && base < SAFE_END && time < SAFE_END)) throw new Refused('UnsafeNumber', 'a term, base or time of 2^53 or more')
  for (const rec of records) checkSafe(rec)
  return { head: { resource, group, term, base, time }, records }
}
