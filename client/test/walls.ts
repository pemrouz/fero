// The client's walls (client DESIGN 1), as a check over a folder of sources. walls.test.ts
// runs it on client/src and client/test, and on planted copies, each of which must break it.
//
// In client/src:
// - every file is TypeScript (`.ts`), none is a link, and every folder is read, a
//   node_modules folder too, so no code sits where the walls do not read it;
// - an import names a file inside client/src, a Node builtin only in world.ts (and node:fs
//   in rule-env.ts, which a runner loads and no module imports), or `data` only in data.ts.
//   So nothing of server/, world/ or crates/ comes in, no outside package, and no native code;
// - an import is a path written plainly, as text in the code: never one made at run time, and
//   none with a character but letters, digits and `. _ / @ : -` (a backslash, a percent sign
//   or a tab, which Node reads as other paths);
// - outside world.ts, no module is loaded but by an import: no `require`, `createRequire`,
//   `process.getBuiltinModule`, `process.binding` or `dlopen`;
// - only world.ts names a socket (`net`, `WebSocket`, `fetch`, ...), after a dot too
//   (`globalThis.fetch`), and only world.ts holds a socket's or a loader's name as a string's
//   whole text (`globalThis['fetch']`, `process['binding']`);
// - no file names `WeakRef` or `FinalizationRegistry` (`link-ends.1`: the collector never
//   ends a link);
// - no file but owner.ts names `answerForTests`, in code or as a string's whole text, its
//   escapes read (`'answer\u0046orTests'`), and none takes owner.ts whole: no `import * as`,
//   no `export *` and no `import()` of it. A name built at run time then has no object to be
//   looked up on, so only tests answer card 0011's questions before the owner does (client
//   DESIGN 2.12 pick 10). `ownerWall` checks the same over server/'s product code.
// In client/test: an import never reaches server/, world/ or crates/ (a test reads crates'
// golden files as files, never as code), no file is a link, and an import is a path written
// plainly, loaded by an import, as in client/src, a loader's name as a string included (but in
// walls.ts, whose strings are the names it looks for).
//
// Code is read through rule-scan's mask: comments are blanked, strings set apart, and the code
// inside a template's `${ }` read as code. The limits, as the clock lint states its own: a
// name built at run time (globalThis['Web' + 'Socket']), and code outside the two folders.
//
// The clock, the random source and the timers are the recorder page's clock lint
// (tools/clock-lint.mjs), which walls.test.ts runs; this check keeps the sockets, as the page
// says.
import fs from 'node:fs'
import path from 'node:path'
import { mask } from '../../tools/rule-scan.mjs'

/** One break of a wall: the file, relative to the folder checked, and what is wrong. */
export interface Break { file: string, what: string }

const CODE = /\.(?:ts|mts|cts|tsx|js|mjs|cjs|jsx)$/
const SOCKETS = /(?<![\w$])(?:WebSocket|WebSocketStream|XMLHttpRequest|EventSource|RTCPeerConnection|WebTransport|fetch)(?![\w$])/g
const COLLECTOR = /(?<![\w$])(?:WeakRef|FinalizationRegistry)(?![\w$])/g
const LOADERS = /(?<![\w$])(?:require|createRequire|getBuiltinModule|_linkedBinding|dlopen)(?![\w$])|(?<![\w$])process\s*(?:\?\.|\.)\s*binding(?![\w$])/g
const SOCKET_MODULES = new Set(['net', 'tls', 'dgram', 'http', 'https', 'http2', 'dns', 'undici', 'ws'])
/** The test-only setter of card 0011's answers (client/src/owner.ts): named in owner.ts alone. */
const OWNER_SETTER = /(?<![\w$])answerForTests(?![\w$])/g
/** The forms that take a module whole: `import * as`, `export *`, `import()`; the path is group 2. */
const WHOLE = [
  /(?<![\w$.])import\s+(?:type\s+)?(?:[\w$]+\s*,\s*)?\*\s*as\s+[\w$]+\s*from\s*(['"])([^'"\n]*)\1/g,
  /(?<![\w$.])export\s+(?:type\s+)?\*(?:\s*as\s+(?:[\w$]+|'[^'\n]*'|"[^"\n]*"))?\s*from\s*(['"])([^'"\n]*)\1/g,
  /(?<![\w$.])import\s*\(\s*(['"])([^'"\n]*)\1/g,
]
/** The socket and loader names, as a string's whole text: `globalThis['fetch']`. */
const SOCKET_NAMES = new Set(['WebSocket', 'WebSocketStream', 'XMLHttpRequest', 'EventSource', 'RTCPeerConnection', 'WebTransport', 'fetch'])
const LOADER_NAMES = new Set(['require', 'createRequire', 'getBuiltinModule', '_linkedBinding', 'dlopen', 'binding'])

/** Every entry under `dir`, as paths relative to it, sorted, each marked when it is a link. */
const entries = (dir: string): Array<{ file: string, link: boolean }> => {
  const out: Array<{ file: string, link: boolean }> = []
  const walk = (d: string): void => {
    for (const e of fs.readdirSync(d, { withFileTypes: true })) {
      const p = path.join(d, e.name)
      if (e.isSymbolicLink()) out.push({ file: path.relative(dir, p), link: true })
      else if (e.isDirectory()) walk(p)
      else out.push({ file: path.relative(dir, p), link: false })
    }
  }
  walk(dir)
  return out.sort((a, b) => (a.file < b.file ? -1 : a.file > b.file ? 1 : 0))
}

/** Every file of code under `dir`, as paths relative to it, sorted; links left out. */
export const sources = (dir: string): string[] => entries(dir).filter(e => !e.link && CODE.test(e.file)).map(e => e.file)

/** A source with its comments blanked, and which of its places sit inside a string. */
const read = (code: string): { text: string, quoted: Uint8Array } => {
  const quoted = new Uint8Array(code.length)
  return { text: mask(code, false, quoted), quoted }
}

/** The text of each string that starts in code, up to its end or its first `${`. */
const strings = (code: string, quoted: Uint8Array): string[] => {
  const out: string[] = []
  for (let k = 0; k < code.length; k++) {
    const q = code[k] as string
    if (!quoted[k] || (k > 0 && quoted[k - 1]) || !'\'"`'.includes(q)) continue
    let end = k + 1
    while (end < code.length && quoted[end] && code[end] !== q) { if (code[end] === '\\') end++; end++ }
    out.push(code.slice(k + 1, end))
  }
  return out
}

/** Each match of `re` in `text` whose first character is code, not inside a string. */
const inCode = (text: string, quoted: Uint8Array, re: RegExp): RegExpExecArray[] =>
  [...text.matchAll(re)].filter(m => !quoted[(m.index ?? 0) + (m[0].length - m[0].trimStart().length)])

/**
 * The modules a source names: the path after each `from` (an import or an export from, with
 * named, string-named or no bindings), each bare `import '...'`, and each import() or
 * require() of a quoted path; and how many import() or require() calls take anything else.
 */
export const specifiers = (code: string): { written: string[], made: number } => {
  const { text, quoted } = read(code)
  const written: string[] = []
  const take = (re: RegExp): void => { for (const m of inCode(text, quoted, re)) written.push(m[2] ?? '') }
  take(/(?<![\w$.])from\s*(['"])([^'"\n]*)\1/g)
  take(/(?<![\w$.])import\s*(['"])([^'"\n]*)\1/g)
  take(/(?<![\w$.])import\s*\(\s*(['"])([^'"\n]*)\1\s*[,)]/g)
  take(/(?<![\w$.])require\s*\(\s*(['"])([^'"\n]*)\1\s*\)/g)
  const all = inCode(text, quoted, /(?<![\w$.])(?:import|require)\s*\(/g).length
  const literal = inCode(text, quoted, /(?<![\w$.])(?:import|require)\s*\(\s*(['"])[^'"\n]*\1\s*[,)]/g).length
  return { written, made: all - literal }
}

const builtin = (s: string): string | null => {
  const name = (s.startsWith('node:') ? s.slice(5) : s).split('/')[0] ?? s
  return s.startsWith('node:') || SOCKET_MODULES.has(name) ? name : null
}

/**
 * Why a path is not written plainly: a backslash, a percent sign, any other character than
 * letters, digits and `. _ / @ : -` (Node's URL reading drops a tab or a line break, so
 * `'.<tab>./'` is `'../'`), or a path from the root or a scheme.
 */
const unplain = (s: string): string | null =>
  s.includes('\\') ? 'a backslash' : s.includes('%') ? 'a percent sign'
    : /[^A-Za-z0-9._/@:-]/.test(s) ? 'a character other than letters, digits and . _ / @ : -'
      : !s.startsWith('node:') && /^(?:\/|[A-Za-z][\w+.-]*:)/.test(s) ? 'a root or a scheme' : null

/** A string's text with its escapes read, as JavaScript reads them: `answer\u0046orTests` is the setter's name. */
export const unescape = (raw: string): string =>
  raw.replace(/\\(?:u\{([0-9a-fA-F]+)\}|u([0-9a-fA-F]{4})|x([0-9a-fA-F]{2})|(\r\n|[\s\S]))/g, (_m, cp: string | undefined, u: string | undefined, x: string | undefined, c: string | undefined) => {
    if (cp !== undefined) return String.fromCodePoint(parseInt(cp, 16))
    if (u !== undefined || x !== undefined) return String.fromCharCode(parseInt((u ?? x) as string, 16))
    const plain: Record<string, string> = { n: '\n', r: '\r', t: '\t', b: '\b', f: '\f', v: '\v', 0: '\0', '\n': '', '\r\n': '' }
    return plain[c as string] ?? (c as string)
  })

/**
 * Card 0011's seam (client DESIGN 2.12 pick 10): no source under `dir` but `owner`, the absolute
 * path of client/src/owner.ts, names `answerForTests` in code or as a string's whole text, its
 * escapes read; and none takes owner.ts whole, by `import * as`, `export *` or `import()`, so
 * a name built at run time has no object to be looked up on. With `tests`, folders named
 * `test` and files named `*.test.ts` are tests, which may answer the questions, and are not
 * read; client/src has none, so there every file is read.
 */
export const ownerWall = (dir: string, owner: string, tests = false): Break[] => {
  const breaks: Break[] = []
  for (const file of sources(dir)) {
    if (tests && (file.split(path.sep).includes('test') || /\.test\.[cm]?[jt]sx?$/.test(file))) continue
    const at = path.join(dir, file)
    if (at === owner) continue
    const code = fs.readFileSync(at, 'utf8')
    const { text, quoted } = read(code)
    const say = (what: string): void => { breaks.push({ file, what }) }
    if (inCode(text, quoted, OWNER_SETTER).length > 0 || strings(code, quoted).some((s) => unescape(s) === 'answerForTests')) {
      say('names answerForTests, which only tests call, outside owner.ts')
    }
    for (const re of WHOLE) {
      for (const m of inCode(text, quoted, re)) {
        const s = m[2] ?? ''
        if ((s.startsWith('./') || s.startsWith('../')) && path.resolve(path.dirname(at), s) === owner) say(`takes owner.ts whole (${m[0].trim()})`)
      }
    }
  }
  return breaks
}

/** The walls of client/src, checked over `dir`. */
export const srcWalls = (dir: string): Break[] => {
  const breaks: Break[] = []
  for (const e of entries(dir)) {
    if (e.link) breaks.push({ file: e.file, what: 'a link, which the walls do not follow' })
    else if (!e.file.endsWith('.ts') || e.file.endsWith('.d.ts')) breaks.push({ file: e.file, what: 'not a .ts file' })
  }
  for (const file of sources(dir)) {
    const code = fs.readFileSync(path.join(dir, file), 'utf8')
    const { text, quoted } = read(code)
    const say = (what: string): void => { breaks.push({ file, what }) }
    const { written, made } = specifiers(code)
    if (made > 0) say('an import whose path is made at run time')
    for (const s of written) {
      const odd = unplain(s)
      if (odd !== null) { say(`imports ${s}, a path with ${odd}`); continue }
      const node = builtin(s)
      if (node !== null) {
        if (file === 'world.ts') continue
        if (file === 'rule-env.ts' && node === 'fs') continue
        say(`imports the builtin ${s}${SOCKET_MODULES.has(node) ? ', a socket' : ''}, outside world.ts`)
      } else if (s === 'data' || s.startsWith('data/')) {
        if (file !== 'data.ts') say(`imports ${s}, outside data.ts`)
      } else if (s.startsWith('./') || s.startsWith('../')) {
        const to = path.resolve(dir, path.dirname(file), s)
        if (to !== dir && !to.startsWith(dir + path.sep)) say(`imports ${s}, outside client/src`)
        else if (/\.(node|wasm)$/.test(s)) say(`imports native code, ${s}`)
      } else {
        say(`imports the package ${s}`)
      }
    }
    if (file !== 'world.ts') {
      const loader = inCode(text, quoted, LOADERS)[0]
      if (loader !== undefined) say(`loads a module by ${loader[0].trim()}, not by an import, outside world.ts`)
      const socket = inCode(text, quoted, SOCKETS)[0]
      if (socket !== undefined) say(`names a socket (${socket[0].trim()}), outside world.ts`)
      for (const name of strings(code, quoted)) {
        if (SOCKET_NAMES.has(name)) say(`names a socket ('${name}') as a string, outside world.ts`)
        if (LOADER_NAMES.has(name)) say(`names a loader ('${name}') as a string, outside world.ts`)
      }
    }
    const collector = inCode(text, quoted, COLLECTOR)[0]
    if (collector !== undefined) say(`names ${collector[0]}`)
  }
  // Only tests answer card 0011's questions before the owner does (client DESIGN 2.12 pick 10).
  breaks.push(...ownerWall(dir, path.join(dir, 'owner.ts')))
  return breaks
}

/** The walls of client/test: no import reaches server/, world/ or crates/ under `root`. */
export const testWalls = (dir: string, root: string): Break[] => {
  const breaks: Break[] = []
  const banned = ['server', 'world', 'crates'].map(d => path.join(root, d))
  for (const e of entries(dir)) if (e.link) breaks.push({ file: e.file, what: 'a link, which the walls do not follow' })
  for (const file of sources(dir)) {
    const code = fs.readFileSync(path.join(dir, file), 'utf8')
    const { text, quoted } = read(code)
    const say = (what: string): void => { breaks.push({ file, what }) }
    const { written, made } = specifiers(code)
    if (made > 0) say('an import whose path is made at run time')
    const loader = inCode(text, quoted, LOADERS)[0]
    if (loader !== undefined) say(`loads a module by ${loader[0].trim()}, not by an import`)
    // walls.ts holds the loaders' names as the strings it looks for, so it alone is not read so.
    if (file !== 'walls.ts') for (const name of strings(code, quoted)) if (LOADER_NAMES.has(name)) say(`names a loader ('${name}') as a string`)
    for (const s of written) {
      const odd = unplain(s)
      if (odd !== null) { say(`imports ${s}, a path with ${odd}`); continue }
      if (/\.(node|wasm)$/.test(s)) say(`imports native code, ${s}`)
      if (!s.startsWith('./') && !s.startsWith('../')) continue
      const to = path.resolve(dir, path.dirname(file), s)
      for (const b of banned) if (to === b || to.startsWith(b + path.sep)) say(`imports ${s}, from ${path.basename(b)}/`)
    }
  }
  return breaks
}
