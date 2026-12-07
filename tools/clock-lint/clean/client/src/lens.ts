// A fixture for tools/clock-lint.mjs --selftest, not product code. It takes time and ids from
// the one file, as product code must; this comment may say Date.now() and Math.random().
import { now, draw } from './world.ts'

export const stamp = (): string => `at ${now()}, drew ${draw()}; not Date.now()`
export const label = 'setTimeout and performance are only words here'
