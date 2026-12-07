// The client's walls (client DESIGN 1), as a check over a folder of sources. walls.test.ts
// runs it on client/src and client/test, and on planted copies, each of which must break it.
//
// In client/src:
// - an import names a file inside client/src, a Node builtin only in world.ts (and node:fs
//   in rule-env.ts, which a runner loads and no module imports), or `data` only in data.ts.
//   So nothing of server/, world/ or crates/ comes in, no outside package, and no native code;
// - an import is a written path, never one made at run time;
// - only world.ts names a socket (`net`, `WebSocket`, ...);
// - no file names `WeakRef` or `FinalizationRegistry` (`link-ends.1`: the collector never
//   ends a link).
// In client/test: an import never reaches server/, world/ or crates/ (a test reads crates'
// golden files as files, never as code).
//
// The clock, the random source and the timers are the recorder page's clock lint
// (tools/clock-lint.mjs); this check keeps the sockets, as the page says.
import fs from 'node:fs'
import path from 'node:path'
import { mask } from '../../tools/rule-scan.mjs'

/** One break of a wall: the file, relative to the folder checked, and what is wrong. */
export interface Break { file: string, what: string }

const SOURCE = /\.(ts|mts|js|mjs)$/
const SOCKETS = /\b(WebSocket|WebSocketStream|XMLHttpRequest|EventSource|RTCPeerConnection|WebTransport)\b|\bfetch\s*\(/g
const COLLECTOR = /\b(WeakRef|FinalizationRegistry)\b/g
const SOCKET_MODULES = new Set(['net', 'tls', 'dgram', 'http', 'https', 'http2', 'dns', 'undici', 'ws'])

/** Every source file under `dir`, as paths relative to it, sorted. */
export const sources = (dir: string): string[] => {
  const out: string[] = []
  const walk = (d: string): void => {
    for (const e of fs.readdirSync(d, { withFileTypes: true })) {
      const p = path.join(d, e.name)
      if (e.isDirectory()) { if (e.name !== 'node_modules' && !e.name.startsWith('.')) walk(p) } else if (SOURCE.test(e.name) && !e.name.endsWith('.d.ts')) out.push(path.relative(dir, p))
    }
  }
  walk(dir)
  return out.sort()
}

/** A source with its comments blanked, and which of its places sit inside a string. */
const read = (code: string): { text: string, quoted: Uint8Array } => {
  const quoted = new Uint8Array(code.length)
  return { text: mask(code, false, quoted), quoted }
}

/** Each match of `re` in `text` whose first character is code, not inside a string. */
const inCode = (text: string, quoted: Uint8Array, re: RegExp): RegExpExecArray[] =>
  [...text.matchAll(re)].filter(m => !quoted[(m.index ?? 0) + (m[0].length - m[0].trimStart().length)])

/** The modules a source names: its imports, exports from, dynamic imports and requires. */
export const specifiers = (code: string): { written: string[], made: number } => {
  const { text, quoted } = read(code)
  const written: string[] = []
  const take = (re: RegExp): void => { for (const m of inCode(text, quoted, re)) written.push(m[2] ?? '') }
  take(/(?:^|(?<=[^\w$.]))(?:import|export)\s+(?:type\s+)?[^'";]*?\bfrom\s*(['"])([^'"\n]*)\1/g)
  take(/(?:^|(?<=[^\w$.]))import\s*(['"])([^'"\n]*)\1/g)
  take(/(?:^|(?<=[^\w$.]))import\s*\(\s*(['"])([^'"\n]*)\1\s*[,)]/g)
  take(/(?:^|(?<=[^\w$.]))require\s*\(\s*(['"])([^'"\n]*)\1\s*\)/g)
  const all = inCode(text, quoted, /(?:^|(?<=[^\w$.]))(?:import|require)\s*\(/g).length
  const literal = inCode(text, quoted, /(?:^|(?<=[^\w$.]))(?:import|require)\s*\(\s*(['"])[^'"\n]*\1\s*[,)]/g).length
  return { written, made: all - literal }
}

const builtin = (s: string): string | null => {
  const name = s.startsWith('node:') ? s.slice(5) : s
  return s.startsWith('node:') || SOCKET_MODULES.has(name) ? name.split('/')[0] ?? name : null
}

/** The walls of client/src, checked over `dir`. */
export const srcWalls = (dir: string): Break[] => {
  const breaks: Break[] = []
  for (const file of sources(dir)) {
    const code = fs.readFileSync(path.join(dir, file), 'utf8')
    const { text, quoted } = read(code)
    const say = (what: string): void => { breaks.push({ file, what }) }
    const { written, made } = specifiers(code)
    if (made > 0) say('an import whose path is made at run time')
    for (const s of written) {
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
    const socket = inCode(text, quoted, SOCKETS)[0]
    if (file !== 'world.ts' && socket !== undefined) say(`names a socket (${socket[0].trim()}), outside world.ts`)
    const collector = inCode(text, quoted, COLLECTOR)[0]
    if (collector !== undefined) say(`names ${collector[0]}`)
  }
  return breaks
}

/** The wall of client/test: no import reaches server/, world/ or crates/ under `root`. */
export const testWalls = (dir: string, root: string): Break[] => {
  const breaks: Break[] = []
  const banned = ['server', 'world', 'crates'].map(d => path.join(root, d))
  for (const file of sources(dir)) {
    const { written } = specifiers(fs.readFileSync(path.join(dir, file), 'utf8'))
    for (const s of written) {
      if (!s.startsWith('./') && !s.startsWith('../')) continue
      const to = path.resolve(dir, path.dirname(file), s)
      for (const b of banned) if (to === b || to.startsWith(b + path.sep)) breaks.push({ file, what: `imports ${s}, from ${path.basename(b)}/` })
    }
  }
  return breaks
}
