// The fault printer (`fault.1`): what the app's own code throws in a callback, a listener or
// a view becomes one line on stderr per bug, and fero carries on. It never goes up into a
// link's step, a socket handler or a timer, where it would cut fero's own work short.
//
// A bug is where it threw (the caller's words, such as "connect callback"), the thrown
// value's kind, and the app's own place in the stack: the first frame with a file that is
// not fero's own. Never the message or a row: a callback that throws on ten thousand rows is
// one line, and a row's text cannot forge a new line. The text of the line is cut and
// cleaned of control characters, and the printer never throws, whatever was thrown.
//
// It reads no clock, so the cap on reading stacks counts throws, not time: for one place and
// kind a stack is read for each of the first 64 throws, then for one throw in 64, picked by a
// hash of the throw's count. A fixed step (every 64th) can fall on the first bug's throws for
// ever when a second bug's throws come between them in a pattern; the hash does not line up
// with a pattern, so the second bug gets its line after about 64 of its own throws, however
// they fall. An Error of another realm counts as an Error. A thrown value that cannot even be
// looked at prints one line for its place, as every bug does.

/** Where a line goes: one call per line, with no line break in it. */
export type Sink = (line: string) => void

/** stderr, where fero's own lines go too: each is `clean` text. */
export const stderr: Sink = (line) => { console.error(line) }

/** The printer: `say(where, thrown)`. */
export type Printer = (where: string, thrown: unknown) => void

const KEYS_MAX = 1_000
const STACK_READS = 64
/** Past the first reads, a throw's stack is read when its count's hash has its top 6 bits clear: 1 in 64. */
const PICK_SHIFT = 26
const TEXT_MAX = 300

/** A property of a thrown value, or undefined when reading it throws. */
const read = (e: unknown, k: string): unknown => {
  try {
    return e !== null && (typeof e === 'object' || typeof e === 'function') ? (e as Record<string, unknown>)[k] : undefined
  } catch {
    return undefined
  }
}

/** Text with no control character, at most `max` characters long. */
export const clean = (s: string, max: number = TEXT_MAX): string => {
  let t = ''
  let gap = false
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i)
    if (c < 0x20 || (c >= 0x7f && c <= 0x9f) || c === 0x2028 || c === 0x2029) { gap = true; continue }
    if (gap) { t += ' '; gap = false }
    t += s[i]
    if (t.length > max) break
  }
  if (gap) t += ' '
  return t.length > max ? `${t.slice(0, max - 1)}…` : t
}

/** A thrown value as text, whatever it is. It never throws. */
export const errText = (e: unknown): string => {
  try {
    const message = read(e, 'message')
    if (typeof message === 'string') {
      const name = read(e, 'name')
      return `${typeof name === 'string' ? name : 'Error'}: ${message}`
    }
    if (typeof e === 'string') return e
    if (e === null || e === undefined || typeof e === 'number' || typeof e === 'boolean' || typeof e === 'bigint') return String(e)
    if (typeof e === 'symbol') return e.toString()
    return `a thrown ${kindOf(e)}`
  } catch {
    return 'a thrown value that could not be read'
  }
}

/** Whether a thrown value is an Error, of this realm or another; false when it cannot be read. */
const isError = (e: unknown): boolean => {
  try {
    return e instanceof Error || Object.prototype.toString.call(e) === '[object Error]'
  } catch {
    return false
  }
}

/** The kind of a thrown value: its constructor's name, or its type. */
export const kindOf = (e: unknown): string => {
  if (e === null) return 'null'
  if (typeof e !== 'object' && typeof e !== 'function') return typeof e
  try {
    const proto = Object.getPrototypeOf(e) as { constructor?: { name?: unknown } } | null
    const name = proto === null ? undefined : read(proto.constructor, 'name')
    return typeof name === 'string' && name !== '' ? clean(name, 60) : 'object'
  } catch {
    return 'object'
  }
}

/**
 * The app's place in a stack: the first frame with a file that is not under one of `own`
 * (fero's own files, given as URL or path prefixes), as `file:line:col`, or '' if none.
 */
export const placeIn = (stack: string, own: readonly string[]): string => {
  const lines = stack.split('\n')
  for (let i = 1; i < lines.length && i <= 32; i++) {
    const m = /(?:\(|\bat )((?:file|https?):\/\/[^\s()]+|\/[^\s()]+|[A-Za-z]:\\[^\s()]+):(\d+):(\d+)\)?\s*$/.exec(lines[i] ?? '')
    if (m === null) continue
    const file = m[1] ?? ''
    if (own.some(p => file.startsWith(p))) continue
    return `${file}:${m[2]}:${m[3]}`
  }
  return ''
}

/** `, at <place>`: the app's place in a thrown Error's stack, or '' where there is none. */
export const placeOf = (e: unknown, own: readonly string[]): string => {
  const stack = isError(e) ? read(e, 'stack') : undefined
  const place = typeof stack === 'string' ? placeIn(stack, own) : ''
  return place === '' ? '' : `, at ${clean(place)}`
}

/** fero's client files, as their URL's prefix. Not by `new URL`, which a page's bundler takes for a file to copy beside its bundle. */
export const CLIENT_ROOT: string = import.meta.url.slice(0, import.meta.url.lastIndexOf('/') + 1)

/**
 * A fault printer. `write` gets each line (stderr through `console.error` by default); `own`
 * lists the prefixes of fero's own files, which a place in the stack skips.
 */
export const printer = (write: Sink = stderr, own: readonly string[] = [CLIENT_ROOT]): Printer => {
  const seen = new Set<string>()
  const stacks = new Map<string, number>()
  return (where: string, thrown: unknown): void => {
    try {
      const head = `${clean(where, 80)}\0${kindOf(thrown)}`
      let place = ''
      if (isError(thrown)) {
        if (stacks.size >= KEYS_MAX) stacks.clear()
        const n = (stacks.get(head) ?? 0) + 1
        stacks.set(head, n)
        if (n <= STACK_READS || Math.imul(n, 0x9e3779b1) >>> PICK_SHIFT === 0) {
          place = placeOf(thrown, own)
        } else {
          return
        }
      }
      const key = `${head}\0${place}`
      if (seen.has(key)) return
      if (seen.size >= KEYS_MAX) seen.clear()
      seen.add(key)
      write(`fero: ${clean(where, 80)} threw (${clean(errText(thrown))}${place}); fero carried on`)
    } catch {
      try {
        const key = `${typeof where === 'string' ? where.slice(0, 80) : ''}\0unprintable`
        if (seen.has(key)) return
        if (seen.size >= KEYS_MAX) seen.clear()
        seen.add(key)
        write('fero: app code threw, and its error could not be printed; fero carried on')
      } catch { /* nothing more to do */ }
    }
  }
}
