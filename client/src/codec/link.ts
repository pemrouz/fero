// The link family (SHAPES 7.3): HELLO, once per link, and PING. The twin of wire's link.rs.
//
// **HELLO**
//
// | # | Field | Bytes |
// |---|---|---|
// | 1 | project | text |
// | 2 | protocol version | u8 |
// | 3 | lowest version | u8 |
// | 4 | role | u8: 1 a member, 2 a client |
// | 5 | member id | id16; zero from a client |
// | 6 | nonce | 16 bytes, fresh for each link |
//
// It has no flag. A role other than 1 or 2 is refused BadCode, and a client's member id that is
// not zero NotZero.
//
// **PING**: field 1, the sender's clock, a u64 of milliseconds since 1970, kept as a JavaScript
// number (UnsafeNumber from 2^53, once every other check has passed); field 2, what the sender
// says of itself, rides in the message's flags, with no body byte: bit 0 draining, bit 1
// retiring.
//
// Each writer puts a whole message, its head and its length included, refuses what the read
// refuses, and leaves the writer as it was. Each reader takes a message's flags and body as the
// frame's walk gave them, and must take the whole body (Trailing).
import { Reader, Writer, Refused, SAFE_END, checkUint, isWide } from './num.ts'
import { readText, putText } from './text.ts'
import { HELLO, PING, beginMessage, checkFlags, endMessage } from './frame.ts'
import { checkId16, isZeroId, readId16 } from './cursor.ts'

/** HELLO field 4: who is calling. */
export type Role = 'member' | 'client'

/** A HELLO. The ids are 16 bytes each. */
export interface Hello { project: string, version: number, lowest: number, role: Role, member: Uint8Array, nonce: Uint8Array }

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
    const member = checkId16(h.member, 'member id')
    if (h.role === 'client' && !isZeroId(member)) throw new Refused('NotZero', 'a client\'s member id')
    w.raw(member)
    w.raw(checkId16(h.nonce, 'nonce'))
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
    default: throw new Refused('BadCode', 'a role other than 1 or 2')
  }
  const member = readId16(r)
  if (role === 'client' && !isZeroId(member)) throw new Refused('NotZero', 'a client\'s member id')
  const nonce = readId16(r)
  if (!r.done()) throw new Refused('Trailing')
  return { project, version, lowest, role, member, nonce }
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
