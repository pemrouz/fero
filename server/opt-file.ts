// A `fero.opt.ts` file's text, read as data and never run (spec/SURFACE.md 5.7 pick 4). config.ts
// is its one caller: this file opens nothing.

/**
 * Reads a `fero.opt.ts` file's text as data: `export default`, one object literal of plain
 * values (texts in either quote, numbers, true, false, null, arrays and objects, keys as names
 * or quoted, a comma after the last item), then an optional `;`, comments anywhere between.
 * Gives the object, or the line of the first thing that is not data and what it is. What it
 * takes is also a module that exports the same object: so a carriage return inside a text, `\0`
 * before a digit and a key `__proto__` are refused.
 */
export const readOpt = (text: string): { value: Record<string, unknown> } | { line: number, what: string } => {
  let i = 0
  class Stop extends Error {
    readonly what: string
    readonly at: number
    constructor(what: string, at: number) {
      super(what)
      this.what = what
      this.at = at
    }
  }
  const fail = (what: string, at = i): never => { throw new Stop(what, at) }
  const skip = (): void => {
    for (;;) {
      while (i < text.length && /\s/.test(text[i] ?? '')) i++
      if (text.startsWith('//', i)) {
        while (i < text.length && text[i] !== '\n') i++
      } else if (text.startsWith('/*', i)) {
        const end = text.indexOf('*/', i + 2)
        if (end < 0) fail('a comment that does not end')
        i = end + 2
      } else return
    }
  }
  const word = (): string => {
    const m = /^[A-Za-z_$][\w$]*/.exec(text.slice(i, i + 256))
    return m === null ? '' : m[0]
  }
  const ESC: Readonly<Record<string, string>> = { n: '\n', t: '\t', r: '\r', b: '\b', f: '\f', v: '\v', 0: '\0', '\\': '\\', '\'': '\'', '"': '"', '/': '/' }
  const str = (): string => {
    const q = text[i++]
    let out = ''
    for (;;) {
      // A module ends a text at a line's end, a carriage return's too.
      if (i >= text.length || text[i] === '\n' || text[i] === '\r') fail('a text that does not end on its line')
      const c = text[i++]
      if (c === q) return out
      if (c !== '\\') { out += c; continue }
      const e = text[i++]
      // A module is strict, and refuses `\0` before a digit (an old octal escape).
      if (e === '0' && /[0-9]/.test(text[i] ?? '')) fail('an escape \\0 followed by a digit, which a module refuses', i - 2)
      if (e === 'u') {
        const h = text.slice(i, i + 4)
        if (!/^[0-9a-fA-F]{4}$/.test(h)) fail('an escape that is not \\uXXXX', i - 2)
        out += String.fromCharCode(parseInt(h, 16))
        i += 4
      } else if (e !== undefined && Object.hasOwn(ESC, e)) out += ESC[e]
      else fail('an escape that is not data', i - 2)
    }
  }
  /** From an opening bracket to `end`: `one` reads each item, a comma between two, one more allowed after the last. */
  const items = (end: string, unsplit: string, one: () => void): void => {
    i++
    for (;;) {
      skip()
      if (text[i] === end) break
      one()
      skip()
      if (text[i] === ',') { i++; continue }
      if (text[i] === end) break
      fail(unsplit)
    }
    i++
  }
  const value = (depth: number): unknown => {
    if (depth > 64) fail('values nested too deep')
    skip()
    const c = text[i]
    if (c === '{') return obj(depth)
    if (c === '[') {
      const out: unknown[] = []
      items(']', 'an array whose items are not split by commas', () => out.push(value(depth + 1)))
      return out
    }
    if (c === '"' || c === '\'') return str()
    if (c === '`') fail('a template text, which may run code')
    const num = /^-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?(?![\w$.])/.exec(text.slice(i, i + 64))
    if (num !== null) { i += num[0].length; return Number(num[0]) }
    const w = word()
    if (w === 'true' || w === 'false' || w === 'null') { i += w.length; return w === 'true' ? true : w === 'false' ? false : null }
    if (text.startsWith('...', i)) fail('a spread, which is code')
    return fail(w === '' ? 'something that is not a value' : `the name ${w}, which is code, not a value`)
  }
  const obj = (depth: number): Record<string, unknown> => {
    const out: Record<string, unknown> = Object.create(null) as Record<string, unknown>
    items('}', 'an object whose items are not split by commas', () => {
      const at = i
      let key: string
      if (text[i] === '"' || text[i] === '\'') key = str()
      else {
        key = word()
        if (key === '') fail(text.startsWith('...', i) ? 'a spread, which is code' : 'a key that is not a name or a text')
        i += key.length
      }
      // A module reads this key as the object's prototype, not as a key.
      if (key === '__proto__') fail('the key __proto__, which a module reads as the object\'s prototype', at)
      if (Object.hasOwn(out, key)) fail(`the key ${key} twice`, at)
      skip()
      if (text[i] !== ':') fail(`a key, ${key}, with no value after a colon`)
      i++
      out[key] = value(depth + 1)
    })
    return out
  }
  try {
    skip()
    if (word() !== 'export') fail('text before export default, or none')
    i += 6
    skip()
    if (word() !== 'default') fail('export with no default')
    i += 7
    skip()
    if (text[i] !== '{') fail('a default that is not one object')
    const got = obj(1)
    skip()
    if (text[i] === ';') i++
    skip()
    if (i < text.length) fail('text after the object')
    return { value: got }
  } catch (e) {
    if (!(e instanceof Stop)) throw e
    return { line: text.slice(0, e.at).split('\n').length, what: e.what }
  }
}
