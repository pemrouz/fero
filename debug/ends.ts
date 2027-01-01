// How calls of a method on a row ended, from the questions their server put to the row's leader in
// it (SHAPES 10.2, call 10; spec/STEPS.md): what each try returned or why it refused, and all it
// wrote. Each is an input, so it is on that server's recording whole. The twin of
// server/handler/ask.ts, which writes them.
import { type AskWrite, readAskWrite } from '../client/src/codec/ask.ts'
import { readSteps } from '../client/src/codec/change.ts'
import type { Reader } from '../client/src/codec/num.ts'
import { readValue } from '../client/src/codec/value.ts'

/** An end: the call's link and number there; the code, 0 for a return; the value returned or the reason; and the writes. */
export interface End { readonly link: number, readonly ask: number, readonly code: number, readonly value: unknown, readonly writes: readonly AskWrite[] }

const END = 1, PLACE = 2

/** The ends among the questions of one call 10. */
export const endsOf = (r: Reader): End[] => {
  // The resource's number, the group and the buffer's size.
  r.varint()
  r.u16()
  r.varint()
  const out: End[] = []
  while (!r.done()) {
    const ends = (r.u8() & END) !== 0, link = r.u32(), ask = r.varint()
    const end = ends ? { code: r.u8(), value: readValue(r) } : null
    const writes = Array.from({ length: r.varint() }, () => readAskWrite(r))
    if (end !== null) out.push({ link, ask, ...end, writes })
    else for (let k = r.varint(); k > 0; k--) {
      const what = r.u8()
      readSteps(r)
      if (what === PLACE) readSteps(r)
    }
  }
  return out
}
