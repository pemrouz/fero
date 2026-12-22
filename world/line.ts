// The line over the WASM build, in bytes (server/DESIGN.md 2.6, its step S1). Each call's input
// is written by server/calls.ts, as the addon's line writes it (spec/SHELL.md 2.8, "As built at
// H8", pick 11): the bytes SHAPES 10.1 draws for it ("The calls' inputs in bytes"), which are
// also the body the tape records for it (SHAPES 10.4: kinds 8, 11 to 16, 19 and 22). It goes to
// one step that takes a call in bytes: the WASM build's.
//
// A call whose input cannot be written in 10.1's bytes is refused by the writer, before it is an
// input, so the tape holds only calls its reader reads (spec/RECORDER.md 7.2 item 4). Here, on
// top, the input written is read as the tape's reader reads its event (world/bytes.ts, held to
// wire's golden files), before the step. At R3 the line in Rust reads it too.
import type { Line } from '../server/line.ts'
import * as calls from '../server/calls.ts'
import type { LineStep } from '../server/calls.ts'
import { readCall, Refused } from './bytes.ts'

export { KIND, type LineStep } from '../server/calls.ts'

/**
 * An input copied out of the buffer it was written in, whatever is written there next: the world's
 * monitors and its tests keep inputs. (A Buffer's slice is a view; a new array made from one copies.)
 */
const own = (input: Uint8Array): Uint8Array => new Uint8Array(input)
const kept = <A extends unknown[]>(write: (...a: A) => Uint8Array) => (...a: A): Uint8Array => own(write(...a))

export const roomInput = kept(calls.roomInput)
export const subInput = kept(calls.subInput)
export const readInput = kept(calls.readInput)
export const listenInput = kept(calls.listenInput)
export const openInput = kept(calls.openInput)
export const closeInput = kept(calls.closeInput)
export const freshInput = kept(calls.freshInput)
export const handInInput = kept(calls.handInInput)

const refuse = (why: string): never => { throw new Error(`fero: a line call refused: ${why}`) }

/** Reads a call's input with `reader`, as the tape reads its event, or refuses the call. */
const read = (reader: typeof readCall, kind: number, input: Uint8Array): Uint8Array => {
  try { reader(kind, input) } catch (e) { if (e instanceof Refused) refuse(`an input the tape's reader refuses (${e.why})`); throw e }
  return input
}

/**
 * The line over a step that takes each call in bytes. Each input is read first by `reader`, the
 * tape's reader of a line call; a test gives another to see that a refusal stops the call.
 */
export const lineOver = (step: LineStep, reader: typeof readCall = readCall): Line =>
  calls.lineOver((kind, input, buf) => step(kind, read(reader, kind, own(input)), buf))
