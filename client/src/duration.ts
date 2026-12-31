// Durations (API 3.1's `Duration`; spec/SURFACE.md 5.13 pick 12): a number of milliseconds or a
// text such as '30s', read to whole milliseconds, and the refusal of anything else.
import { TTL_MOST } from './codec/ask.ts'
import { type FeroError, refused } from './error.ts'

/** Each `Duration` unit's milliseconds (API 3.1's `Duration`). */
const UNITS: Readonly<Record<string, number>> = { ms: 1, s: 1000, m: 60_000, h: 3_600_000, d: 86_400_000 }

/** A `Duration` text's unit, at its end, `ms` before `s`; its number is the text before it. */
const UNIT = /(ms|s|m|h|d)$/

/** A number's text in decimal, trimmed, as `Number()` reads one of 0 or more: digits, maybe a point, maybe an exponent. */
const DECIMAL = /^\+?(\d*)(?:\.(\d*))?(?:[eE]([+-]?\d+))?$/

/** The hint of a Duration refused: a `ttl`'s, a `lease`'s or a `get()`'s `timeout`. */
const durationHint = (what: string): string => `Give a ${what} as milliseconds, or as text such as '30s', '10m', '2h' or '7d': more than 0 and less than 2^53 ms.`

/**
 * The milliseconds of a `Duration` text's number `t` in a unit of `per` ms, rounded up, or with
 * `up` false down, for a bound that the value before rounding must meet: the number
 * as `Number()` reads it (as the type `${number}` takes it), null when that is not finite or is
 * below 0. A decimal is read exactly from its digits once `Number()` has read it, so `'2.007s'`
 * and `'2.007e0s'` are 2,007 ms, where a float's product gives 2,008; a hex, octal or binary whole
 * number from `Number()`, exact below 2^53. Far from the bounds the float decides: none (0), a
 * part of a millisecond below a half (1), or past 2^54 (past the most).
 */
export const textMs = (t: string, per: number, up = true): number | null => {
  const n = Number(t)
  if (!Number.isFinite(n) || n < 0) return null
  const ms = n * per
  if (ms === 0) return 0
  if (ms < 0.5) return up ? 1 : 0
  if (ms > 2 ** 54) return ms
  const d = DECIMAL.exec(t.trim())
  if (d === null) return up ? Math.ceil(ms) : Math.floor(ms)
  const frac = d[2] ?? ''
  const scaled = BigInt(((d[1] ?? '') + frac) || '0') * BigInt(per)
  const shift = BigInt(d[3] ?? '0') - BigInt(frac.length)
  if (shift >= 0n) return Number(scaled * 10n ** shift)
  const scale = 10n ** -shift
  return Number((scaled + (up ? scale - 1n : 0n)) / scale)
}

/**
 * A `Duration` (API 3.1; spec/SURFACE.md 5.13 pick 12) in whole milliseconds, rounded up: a
 * number of milliseconds, or a text of a number and one of `ms`, `s`, `m`, `h` or `d`, its number
 * read as the type `Duration` takes it, by `Number()` ([`textMs`]), so `'1e3s'`, `'.5s'`, `'+1s'`,
 * `' 1s'` and `'0x10s'` are taken. From 1 to `most` ms once rounded; anything else, a negative
 * or `'NaNs'` among them, is null. With `up` false it is rounded down, for a bound the value as
 * given must meet.
 */
export const durationMs = (v: unknown, most: number, up = true): number | null => {
  let ms: number | null = null
  if (typeof v === 'number') {
    if (Number.isFinite(v) && v > 0) ms = up ? Math.ceil(v) : Math.floor(v)
  } else if (typeof v === 'string') {
    const unit = UNIT.exec(v)
    if (unit !== null) ms = textMs(v.slice(0, unit.index), UNITS[unit[1] as string] as number, up)
  }
  return ms === null || ms < 1 || ms > most ? null : ms
}

/** What a refusal names of the value `v` given as a `what`. */
export const named = (what: string, v: unknown): string =>
  `a ${what} of ${typeof v === 'string' ? JSON.stringify(v.slice(0, 32)) : typeof v === 'number' ? String(v) : typeof v}`

/** A `Duration` of up to 2^53 − 1 ms ([`durationMs`]); anything else is `bad-arg`, nothing sent. */
export const durationOf = (resource: string, v: unknown, what = 'ttl', up = true): number | FeroError =>
  durationMs(v, TTL_MOST, up) ?? refused('bad-arg', resource, { detail: named(what, v), hint: durationHint(what) })

/** The most a call's or a write's `timeout` may be: 24 h. */
export const TIMEOUT_MOST = 86_400_000

/**
 * A write's `timeout` (spec/SURFACE.md 5.10 pick 12), how long its caller waits for its answer: a
 * `Duration` from 1 ms to 24 h, undefined for none.
 */
export const timeoutOf = (resource: string, v: unknown): number | undefined | FeroError =>
  v === undefined ? undefined
    : durationMs(v, TIMEOUT_MOST) ?? refused('bad-arg', resource, { detail: named('timeout', v), hint: 'Give timeout as a Duration from 1 ms to 24 h, such as \'5s\'.' })
