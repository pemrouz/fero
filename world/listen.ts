// The listener of `still --listen` (the recorder's page 5.4, as built at R6; NOTES 52's count): a
// view over a server life's `data` for `orders`, which makes `data` listen to the resource and
// read its rows through the backing. This file loads `data`, so the runner loads it only with the
// TypeScript clients, as it loads `outputs.ts`.
import type { Data } from '../server/backing.ts'

/** A row that is a text counts its length; any other counts 0. */
const length = (v: unknown): number => (typeof v === 'string' ? v.length : 0)

/** A second function, so the second view is no shared view of the first (`data` shares a view made twice on one parent). */
const lengthPlusOne = (v: unknown): number => length(v) + 1

/**
 * One listener: the sum of the rows' lengths, kept by `connect`, which makes `data` listen at once.
 * `which` 1 is the first picture of a listener that comes late, `which` 2 a second view over the
 * same source, a full pass of its own. Gives what the sum is now, for the world to see that a
 * view that read nothing is no listener.
 */
export const listen = (data: Data, which: 1 | 2): number => {
  const anchor: { v?: unknown } = {}
  data.map(which === 1 ? length : lengthPlusOne).sum().connect(anchor, 'v')
  return typeof anchor.v === 'number' ? anchor.v : -1
}
