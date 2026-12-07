// A fixture for tools/clock-lint.mjs --selftest, not product code.
import { now } from '../client/src/world.ts'

export const turn = (): number => now()
