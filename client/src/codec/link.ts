// The link family (SHAPES 7.3): HELLO, once per link, and PING. The twin of wire's link.rs.
//
// **HELLO**, its fields in the order of the bytes:
//
// | # | Field | Bytes |
// |---|---|---|
// | 1 | project | text |
// | 2 | protocol version | u8 |
// | 3 | lowest version | u8 |
// | 4 | role | u8: 1 a member, 2 a client, 3 a directory link |
// | 5 | member id | id16 |
// | 7 | disk id | id16 |
// | 6 | nonce | 16 bytes, fresh for each link |
// | 8 | code hashes | varint count, then 16 bytes each |
// | 9 | fold versions | varint count, then each a varint schedule version and a varint fold version, rising strictly |
//
// It has no flag. A role other than 1 to 3 is refused BadCode. A client's HELLO, and a
// directory's own (role 3 with an empty project), name no machine: a member id or a disk id that
// is not zero is NotZero, and a code hash BadCount. Only a member's names fold versions
// (BadCount), and a pair that does not rise above the one before it is BadList. The fold
// versions are bigints, so a server's HELLO is never refused for their size.
//
// **PING**: field 1, the sender's clock, a u64 of milliseconds since 1970, kept as a JavaScript
// number (UnsafeNumber from 2^53, once every other check has passed); field 2, what the sender
// says of itself, rides in the message's flags, with no body byte: bit 0 draining, bit 1
// retiring.
//
// Each writer puts a whole message, its head and its length included, refuses what the read
// refuses, and leaves the writer as it was. Each reader takes a message's flags and body as the
// frame's walk gave them, and must take the whole body (Trailing).
import { Reader, Writer, Refused, SAFE_END, checkList, checkUint, isWide } from './num.ts'
import { readText, putText } from './text.ts'
import { HELLO, PING, beginMessage, checkFlags, endMessage } from './frame.ts'
import { checkId16, isZeroId, readId16 } from './cursor.ts'

/** HELLO field 4: who is calling. */
export type Role = 'member' | 'client' | 'directory'

/** HELLO field 9's pair: data's schedule version, then fero's fold version. */
export interface Fold { schedule: bigint, fold: bigint }

/** A HELLO. The ids and each code hash are 16 bytes. */
export interface Hello {
  project: string, version: number, lowest: number, role: Role, member: Uint8Array, disk: Uint8Array, nonce: Uint8Array,
  hashes: Uint8Array[], folds: Fold[],
}

/** A PING: the clock in milliseconds since 1970, and what the sender says of itself. */
export interface Ping { clock: number, draining: boolean, retiring: boolean }

/** PING's flag bit 0: the sender is draining. */
export const DRAINING = 1
/** PING's flag bit 1: the sender is retiring. */
export const RETIRING = 2

const roleCode = (role: Role): number => {
  switch (role) {
    case 'member': return 1
    case 'client': return 2
    case 'directory': return 3
    default: throw new Refused('Unencodable', `a role of ${String(role)}`)
  }
}

/** Puts a HELLO message. A refusal leaves the writer as it was. */
export const putHello = (w: Writer, h: Hello): void => {
  const start = w.n
  try {
    const at = beginMessage(w, HELLO, 0)
    putText(w, h.project)
    w.u8(checkUint(h.version, 0xff, 'protocol version'))
    w.u8(checkUint(h.lowest, 0xff, 'lowest version'))
    const role = roleCode(h.role)
    w.u8(role)
    const bare = isBare(h.role, h.project)
    const member = checkId16(h.member, 'member id')
    const disk = checkId16(h.disk, 'disk id')
    if (bare && !(isZeroId(member) && isZeroId(disk))) throw new Refused('NotZero', 'an id from a client or a directory')
    w.raw(member)
    w.raw(disk)
    w.raw(checkId16(h.nonce, 'nonce'))
    checkList(h.hashes, 'code hashes')
    if (bare && h.hashes.length !== 0) throw new Refused('BadCount', 'a code hash from a client or a directory')
    w.varint(h.hashes.length)
    for (const x of h.hashes) w.raw(checkId16(x, 'code hash'))
    checkList(h.folds, 'fold versions')
    if (h.role !== 'member' && h.folds.length !== 0) throw new Refused('BadCount', 'a fold version not from a member')
    w.varint(h.folds.length)
    let last: Fold | undefined
    for (const f of h.folds) {
      if (typeof f.schedule !== 'bigint' || typeof f.fold !== 'bigint' || f.schedule < 0n || f.fold < 0n
        || f.schedule >= 2n ** 64n || f.fold >= 2n ** 64n) throw new Refused('Unencodable', 'a fold version that is not a u64')
      if (last !== undefined && !rises(last, f)) throw new Refused('BadList', 'fold versions that do not rise')
      w.varintBig(f.schedule)
      w.varintBig(f.fold)
      last = f
    }
    endMessage(w, at)
  } catch (e) {
    w.n = start
    throw e
  }
}

/** Puts a PING message. A refusal leaves the writer as it was. */
export const putPing = (w: Writer, p: Ping): void => {
  if (typeof p.draining !== 'boolean' || typeof p.retiring !== 'boolean') throw new Refused('Unencodable', 'a state that is not true or false')
  if (isWide(p.clock, 'clock')) throw new Refused('UnsafeNumber', 'a clock of 2^53 or more')
  const at = beginMessage(w, PING, (p.draining ? DRAINING : 0) | (p.retiring ? RETIRING : 0))
  w.u64n(p.clock)
  endMessage(w, at)
}

/** A client, and a directory as it answers on its own link, name no machine (SHAPES 7.3). */
const isBare = (role: Role, project: string): boolean => role === 'client' || (role === 'directory' && project === '')

/** Whether fold version b comes after a, by schedule version and then fold version. */
const rises = (a: Fold, b: Fold): boolean => b.schedule > a.schedule || (b.schedule === a.schedule && b.fold > a.fold)

/** A HELLO's body, read strictly. It has no flag: the frame's walk refused any. */
export const readHello = (body: Uint8Array): Hello => {
  const r = new Reader(body)
  const project = readText(r)
  const version = r.u8()
  const lowest = r.u8()
  let role: Role
  switch (r.u8()) {
    case 1: role = 'member'; break
    case 2: role = 'client'; break
    case 3: role = 'directory'; break
    default: throw new Refused('BadCode', 'a role other than 1 to 3')
  }
  const bare = isBare(role, project)
  const member = readId16(r)
  const disk = readId16(r)
  if (bare && !(isZeroId(member) && isZeroId(disk))) throw new Refused('NotZero', 'an id from a client or a directory')
  const nonce = readId16(r)
  const count = r.varintOrBig()
  if (count > r.left()) throw new Refused('PastEnd')
  const hashes: Uint8Array[] = []
  for (let k = 0; k < count; k++) hashes.push(readId16(r))
  if (bare && hashes.length !== 0) throw new Refused('BadCount', 'a code hash from a client or a directory')
  const n = r.varintOrBig()
  if (role !== 'member' && n !== 0) throw new Refused('BadCount', 'a fold version not from a member')
  if (n > r.left()) throw new Refused('PastEnd')
  const folds: Fold[] = []
  for (let k = 0; k < n; k++) {
    const f = { schedule: r.varintBig(), fold: r.varintBig() }
    const last = folds[folds.length - 1]
    if (last !== undefined && !rises(last, f)) throw new Refused('BadList', 'fold versions that do not rise')
    folds.push(f)
  }
  if (!r.done()) throw new Refused('Trailing')
  return { project, version, lowest, role, member, disk, nonce, hashes, folds }
}

/** A PING's body and flags, read strictly. */
export const readPing = (flags: number, body: Uint8Array): Ping => {
  checkFlags(PING, flags)
  const r = new Reader(body)
  const clock = r.u64OrBig()
  if (!r.done()) throw new Refused('Trailing')
  if (!(clock < SAFE_END)) throw new Refused('UnsafeNumber', 'a clock of 2^53 or more')
  return { clock, draining: (flags & DRAINING) !== 0, retiring: (flags & RETIRING) !== 0 }
}
