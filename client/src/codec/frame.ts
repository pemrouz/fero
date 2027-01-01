// A frame on a link (SHAPES 7.1), and the messages in it (7.2). The twin of wire's frame.rs.
//
// | # | Field | Bytes |
// |---|---|---|
// | 1 | magic | u8: 0xF5 |
// | 2 | protocol version | u8: 1 in slice 1 |
// | 3 | reserved | u16: zero |
// | 4 | body length | u32: the bytes of all the messages; at most the cap the reader's caller gives |
// | 5 | header checksum | crc: over fields 1 to 4, then over each message's bytes in order |
// | 6 | messages | one or more, one after another |
//
// A message is its verb (u8), its flags (u8), its body's length (u32) and its body. A flag bit
// its verb does not name must be zero (`links.3`), so the walk refuses one (BadFlags).
//
// **The verbs read here** are HELLO and PING (7.3, link.ts), ASK and ANSWER (7.5, ask.ts and
// answer.ts), and SUB, SNAP, DELTA, END and CREDIT (7.6, flow.ts). A verb SHAPES 11.1 lists that is not
// read yet (DOOR and DIAG, slice 7; the Raft family, never on a client's link) is refused
// VerbNotYet, and a verb it does not list ends the link (BadVerb). So no
// batch rides a frame read here, and the checksum covers every byte after field 5.
//
// **Writing.** `beginFrame` clears the writer and keeps room for the header; each message is
// put after it by its verb's writer (or `putMessage`, for a message's bytes as they came);
// `sealFrame` checks the frame as the read would, then fills the header and its checksum. The
// client writes each frame whole: wire's frames sealed over parts that several frames share
// serve a server's fan-out, and their bytes are those of a whole frame (client DESIGN 3.3).
//
// **Reading** is strict. `readHead` reads the 12 header bytes, so a reader of a stream knows how
// many body bytes to wait for. `readFrame` takes one whole frame: the header, then the
// checksum, then the walk of its messages, in that order, so a byte changed on the way is named
// BadCrc, not the fault it happens to make. Each message's body is then read by its verb's
// reader, which must take the whole body (Trailing). A message's body is a view of the frame's
// bytes; every verb's reader gives copies.
import { Reader, Writer, Refused, checkUint } from './num.ts'
import { crc32, crcUpdate } from './crc.ts'

/** Field 1: "a fero v5 frame". */
export const MAGIC = 0xf5
/** The protocol version slice 1 speaks (`cluster-version.1`). */
export const VERSION = 1
/** The header's bytes: fields 1 to 5. */
export const HEAD = 12
/** A message's head: its verb, flags and length. */
export const MESSAGE_HEAD = 6
/** The cap slice 1 gives a reader: 2^22 bytes of body, the largest frame there is (SHAPES 1). */
export const CAP = 2 ** 22

export const HELLO = 0x01
export const DOOR = 0x02
export const PING = 0x03
export const DIAG = 0x04
/** The directory's lookup and its answer (SHAPES 7.3; heal.ts): a client's on a directory link. */
export const LOOKUP = 0x07
export const LISTING = 0x08
/** The Raft family (7.4), 0x10 to 0x18. */
export const VOTE = 0x10
export const REPAIRED = 0x18
export const ASK = 0x20
export const ANSWER = 0x21
export const SUB = 0x30
export const SNAP = 0x31
export const DELTA = 0x32
export const END = 0x33
export const CREDIT = 0x34

const U32_MAX = 0xffffffff

/**
 * The flag bits a verb read here names: PING's state (bit 0 draining, bit 1 retiring), ASK's
 * resource check (bit 0; bit 1 is kept for slice 7's trace context, so it is not named yet),
 * ANSWER's seven, SUB's fresh read (bit 0), its place (bit 1) the word it asks (bit 2) and a past (bit 3), SNAP's part (bit 0 first, bit 1 last, bit 2 cut, bit 3 piece)
 * and its entry (bit 4), a DELTA's and an END's entries (bit 0). HELLO, CREDIT, LOOKUP and LISTING name none. VerbNotYet for a verb SHAPES 11.1 lists that is not read here, BadVerb for one it does
 * not list.
 */
export const flagsNamed = (verb: number): number => {
  switch (verb) {
    case HELLO: case CREDIT: case LOOKUP: case LISTING: return 0
    case ASK: case DELTA: case END: return 0b1
    // Bits 2 (disk full) and 3 (drained) are a member's alone (SHAPES 7.3 PING field 2): Node pings
    // member links only (spec/SHELL.md 2.6, `link-pings.1`), so no client link carries them.
    case PING: return 0b11
    case SUB: return 0b1111
    case SNAP: return 0b1_1111
    case ANSWER: return 0b111_1111
    case DOOR: case DIAG: throw new Refused('VerbNotYet')
    default:
      if (verb >= VOTE && verb <= REPAIRED) throw new Refused('VerbNotYet')
      throw new Refused('BadVerb')
  }
}

/** Refuses a flag bit `verb` does not name (BadFlags), and a verb not read here, as flagsNamed. */
export const checkFlags = (verb: number, flags: number): void => {
  if (flags & ~flagsNamed(verb)) throw new Refused('BadFlags')
}

/** A frame's header, read. */
export interface Head { version: number, len: number, crc: number }

/** One message: its verb, its flags, and its body, a view of the frame's bytes. */
export interface Message { verb: number, flags: number, body: Uint8Array }

/** A frame read: its protocol version and its messages, each walked and checked. */
export interface Frame { version: number, messages: Message[] }

/** Clears `w` and keeps room for a frame's header, which sealFrame fills. */
export const beginFrame = (w: Writer): void => {
  w.clear()
  w.room(HEAD)
  w.b.fill(0, 0, HEAD)
  w.n = HEAD
}

/** Puts a message's head with its length left 0; gives where it starts. For the verbs' writers. */
export const beginMessage = (w: Writer, verb: number, flags: number): number => {
  const at = w.n
  w.u8(verb)
  w.u8(flags)
  w.u32(0)
  return at
}

/** Fills a u32 at `i`, inside what is written. */
const u32At = (w: Writer, i: number, v: number): void => {
  const b = w.b
  b[i] = v & 0xff; b[i + 1] = (v >>> 8) & 0xff; b[i + 2] = (v >>> 16) & 0xff; b[i + 3] = (v >>> 24) & 0xff
}

/** Fills the length of the message begun at `at`: the bytes after its head. BadLength past a u32. */
export const endMessage = (w: Writer, at: number): void => {
  const len = w.n - at - MESSAGE_HEAD
  if (!(len >= 0 && len <= U32_MAX)) throw new Refused('BadLength')
  u32At(w, at + 2, len)
}

/** Puts one message, `body` what follows its head. A refusal leaves the writer as it was. */
export const message = (w: Writer, verb: number, flags: number, body: () => void): void => {
  const at = beginMessage(w, verb, flags)
  try {
    body()
    endMessage(w, at)
  } catch (e) {
    w.n = at
    throw e
  }
}

/**
 * Puts one whole message from its verb, flags and body as they stand, as a server passes one
 * on. It refuses what the frame's walk refuses (a verb not read here, a flag bit not named),
 * and leaves the writer as it was. The body is not read: its verb's reader is its check.
 */
export const putMessage = (w: Writer, m: Message): void => {
  checkFlags(checkUint(m.verb, 0xff, 'verb'), checkUint(m.flags, 0xff, 'flags'))
  if (!(m.body instanceof Uint8Array)) throw new Refused('Unencodable', 'a body that is not bytes')
  if (m.body.length > U32_MAX) throw new Refused('BadLength')
  w.u8(m.verb)
  w.u8(m.flags)
  w.u32(m.body.length)
  w.raw(m.body)
}

/**
 * Seals the frame in `w`, begun by beginFrame: checks it as readFrame would (a body of at
 * least one message, BadLength; at most `cap` bytes, TooBig; each message walked), then fills
 * the header with protocol version `version`, the body's length and the checksum. A refusal
 * leaves the writer as it was.
 */
export const sealFrame = (w: Writer, version = VERSION, cap = CAP): void => {
  checkUint(version, 0xff, 'protocol version')
  const len = w.n - HEAD
  if (!(len > 0 && len <= U32_MAX)) throw new Refused('BadLength')
  if (len > cap) throw new Refused('TooBig')
  const walk = new Reader(w.b, HEAD, w.n)
  while (!walk.done()) readMessage(walk)
  const b = w.b
  b[0] = MAGIC
  b[1] = version
  b[2] = 0
  b[3] = 0
  u32At(w, 4, len)
  u32At(w, 8, crcUpdate(crc32(b, 0, 8), b, HEAD, w.n))
}

/**
 * A frame's header, from the start of `bytes`, under a cap of `cap` body bytes: PastEnd for
 * fewer than 12 bytes; BadMagic; NotZero for the reserved field; BadLength for a body of no
 * byte, which holds no message; TooBig for one past `cap`.
 */
export const readHead = (bytes: Uint8Array, cap = CAP): Head => {
  const r = new Reader(bytes)
  if (r.u8() !== MAGIC) throw new Refused('BadMagic')
  const version = r.u8()
  if (r.u16() !== 0) throw new Refused('NotZero')
  const len = r.u32()
  const crc = r.u32()
  if (len === 0) throw new Refused('BadLength')
  if (len > cap) throw new Refused('TooBig')
  return { version, len, crc }
}

/**
 * One message: its verb, which must be one read here, its flags, which must name only bits the
 * verb names, then its length and its body. A refused read leaves the reader where it was.
 */
export const readMessage = (r: Reader): Message => {
  const at = r.at
  try {
    const verb = r.u8()
    const named = flagsNamed(verb)
    const flags = r.u8()
    if (flags & ~named) throw new Refused('BadFlags')
    const len = r.u32()
    return { verb, flags, body: r.take(len) }
  } catch (e) {
    r.at = at
    throw e
  }
}

/**
 * One whole frame, `bytes` holding it and nothing more, under a cap of `cap` body bytes: the
 * header (readHead), then the body's bytes (PastEnd when they end early, Trailing for bytes
 * after), then the checksum (BadCrc), then the walk of every message (readMessage).
 */
export const readFrame = (bytes: Uint8Array, cap = CAP): Frame => {
  const h = readHead(bytes, cap)
  const r = new Reader(bytes, HEAD)
  r.take(h.len)
  if (!r.done()) throw new Refused('Trailing')
  if (crcUpdate(crc32(bytes, 0, 8), bytes, HEAD, bytes.length) !== h.crc) throw new Refused('BadCrc')
  const walk = new Reader(bytes, HEAD)
  const messages: Message[] = []
  while (!walk.done()) messages.push(readMessage(walk))
  return { version: h.version, messages }
}
