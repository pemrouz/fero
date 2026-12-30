// What ends a read (spec/READS.md pick 12): a signal. A read's `signal` is checked here, at its
// call, as one rule for `get()` and `changes()`.
import { type Stop } from './world.ts'

/** Whether `v` is an `AbortSignal`, as a read takes it: an `aborted` flag and listeners. */
export const isSignal = (v: unknown): v is Stop => typeof (v as Stop | null)?.aborted === 'boolean' && typeof (v as Stop).addEventListener === 'function'
