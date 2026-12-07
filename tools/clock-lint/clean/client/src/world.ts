// The one file that may read a clock, a random source or a timer (spec/RECORDER.md 2.9).
// A fixture for tools/clock-lint.mjs --selftest, not product code.
export const now = (): number => Date.now()
export const draw = (): number => Math.random()
export const later = (f: () => void): void => { setTimeout(f, 0) }
