// The line (SHAPES 10.1; server/DESIGN.md 2.6): the one boundary between a server's Rust and
// its JavaScript. Take brings items up, hand-in takes writes down; the other calls subscribe,
// read, listen and open. In slice 1a a test world fills it from the WASM build (world/line.ts);
// in 1b the native addon will, and nothing else changes. Product code reaches it only through
// line() here; only this file puts one in place (the server page's wall 2).
//
// Each method is one of SHAPES 10.1's calls: the comment above it starts `// N: <the call's
// name in 10.1>:`. The line check (tools/line-check.mjs, the server page's gate 13) holds the
// two together, so a call cannot be added here, or to 10.1, alone. Call 4, read health, comes
// in slice 1b with the threads (SHAPES question 25).
//
// Every call's input goes to the Rust side as SHAPES 10.1 draws it in bytes, and is a Node
// input on the tape (spec/RECORDER.md 2.1). Keys and field paths are given here already in
// those bytes, as SHAPES 5.1's lists; the codec that makes them is the client's.
import { worldOn } from '../client/src/world.ts'

/** A row key as SHAPES 5.1's row-key list, in bytes: a count of steps, at least 1, then each. */
export type RowKey = Uint8Array

/** A field path as SHAPES 5.1's field-path list, in bytes: a count of steps, at least 1, then each. */
export type FieldPath = Uint8Array

/** The fields a resource's listeners read (call 7), at least one; `null` says the whole row. */
export type FieldList = readonly FieldPath[]

/** Call 6's five forms (SHAPES 10.1), each answered as the rows stood at the last take. */
export type ReadQuery =
  /** 1: per key, its row number, version and bytes, or "no row". */
  | { form: 'key', keys: readonly RowKey[] }
  /** 2: per row number, the place's key, whether a row is there, then its version and bytes. */
  | { form: 'number', numbers: readonly number[] }
  /** 3: rows from a cursor (0 to start), over one partition or the whole resource (`null`). */
  | { form: 'pass', cursor: number, partition: RowKey | null }
  /** 4: the count of rows. */
  | { form: 'count' }
  /** 5: a reader's streams, by its name part (51 bits). */
  | { form: 'marks', name: number }

/** The line: SHAPES 10.1's calls, as a server's JavaScript makes them. */
export interface Line {
  // 1: hand in: the writes app code made, and the main thread's own asks, as SHAPES 10.2's
  // bytes in buf[0, len). Gives how many were taken.
  handIn(buf: Uint8Array, len: number): number
  // 2: take: the items new since the last take (SHAPES 10.3), into buf. Gives how many bytes;
  // 0 when nothing is new.
  take(buf: Uint8Array): number
  // 3: open or close a subscription: one SUB or END message as SHAPES 7.2 draws it, on local
  // link 0. Gives a sub number, or a code.
  sub(body: Uint8Array): number
  // 5: drain the recorder: the tape's events since the last drain (SHAPES 10.4), into buf.
  // Gives how many bytes.
  drainTape(buf: Uint8Array): number
  // 6: read rows: one of the five forms, into buf. Gives how many bytes.
  read(res: number, q: ReadQuery, buf: Uint8Array): number
  // 7: listen: whether anything listens to a resource's rows, and the fields its listeners
  // read (null: the whole row; always null when nothing listens). The kernel switches its
  // notices at the next take.
  listen(res: number, on: boolean, fields: FieldList | null): void
  // 8: open or close a resource: open by name, with its options as a value (SHAPES 4). Gives
  // the number the other calls name it by.
  open(name: string, opts: Uint8Array): number
  // 8: open or close a resource: close one by its number.
  close(res: number): void
  // 9: a fresh point: Raft's read index of each group of a resource (server/DESIGN.md 2.13).
  // Gives the point's number; a take's kind 12 says when it ended.
  fresh(res: number): number
}

let installed: Line | null = null

/**
 * Puts the line in place, once, before any turn. In slice 1a only a test world's runner calls
 * it: a server outside a world has no line until the addon comes in 1b. So the install asks
 * whether a world is on, one of the three places that may (the server page's wall 4).
 */
export const installLine = (l: Line): void => {
  if (!worldOn()) throw new Error('fero: in slice 1a only a test world installs the line; the addon comes in slice 1b')
  if (installed !== null) throw new Error('fero: a line is already installed')
  installed = l
}

/** Takes the line away, as a world's runner does between seeds. */
export const uninstallLine = (): void => { installed = null }

/** The line. Throws before one is in place. */
export const line = (): Line => {
  if (installed === null) throw new Error('fero: no line is installed')
  return installed
}

// What the text of this file cannot show, the type check holds (the server page's gate 13):
// `Line` has these methods and no more, wherever an interface adds to it; the install takes a
// `Line` and line() gives one, no more; a read has call 6's five forms. The line check holds
// these lists to the methods above and to SHAPES 10.1.
type Exact<A, B> = [A] extends [B] ? ([B] extends [A] ? true : false) : false
type Holds<T extends true> = T
export type LineHolds = [
  Holds<Exact<keyof Line, 'handIn' | 'take' | 'sub' | 'drainTape' | 'read' | 'listen' | 'open' | 'close' | 'fresh'>>,
  Holds<Exact<ReturnType<typeof line>, Line>>,
  Holds<Exact<Parameters<typeof installLine>, [l: Line]>>,
  Holds<Exact<ReadQuery['form'], 'key' | 'number' | 'pass' | 'count' | 'marks'>>,
]
