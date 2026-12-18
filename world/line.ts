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
import { type LineStep, lineOver as callsOver } from '../server/calls.ts'
import { readCall, Refused } from './bytes.ts'

export {
  KIND, type LineStep, roomInput, subInput, readInput, listenInput, openInput, closeInput, freshInput, handInInput,
} from '../server/calls.ts'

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
  callsOver((kind, input, buf) => step(kind, read(reader, kind, input), buf))
