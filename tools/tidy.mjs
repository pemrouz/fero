#!/usr/bin/env node
// Keeps the project small enough to read, and its pages in step with its code.
//
//   node tools/tidy.mjs              check; ends "ok tidy" or lists what is wrong
//   node tools/tidy.mjs --lower      write today's sizes, rounded up a little, over looser numbers in "over"
//   node tools/tidy.mjs --selftest   plant each break in a small tree; every plant must be caught
//
// It fails when:
//   1. a page, a source file or a tree of source passes its cap (tools/tidy.json). A file past its cap
//      before the caps came has its own number in "over": it may shrink, never grow;
//   2. a link on a live page names a file that is not there;
//   3. code or a live page points at a section a page does not have ("SHELL 2.15");
//   4. more lines of code than "story" in tidy.json name the build step that brought them ("since
//      S5a"). Git tells that; a comment says why the code is so;
//   5. a message of the code we ship ("ships" in tidy.json) names a stage of the build ("slice 2").
//      Who reads it cannot know our stages: it says "not built yet".
// What .gitignore leaves out is left out here too.
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { execFileSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'

const here = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')

/** The pages code cites by a word and a section number, and where a bare "DESIGN" points from. */
const PAGES = {
  SHELL: 'spec/SHELL.md', SURFACE: 'spec/SURFACE.md', HEAL: 'spec/HEAL.md', SHAPES: 'spec/SHAPES.md',
  RECORDER: 'spec/RECORDER.md', ROWSTORE: 'spec/ROWSTORE.md',
}
const DESIGNS = ['crates/kernel/DESIGN.md', 'server/DESIGN.md', 'client/DESIGN.md', 'server/derive/DESIGN.md', 'cli/DESIGN.md', 'debug/DESIGN.md']
/** The design page of the folder a file is in, or of the nearest above it. */
const designOf = (file, known) => {
  for (let d = path.posix.dirname(file); d !== '.'; d = path.posix.dirname(d)) if (known.has(`${d}/DESIGN.md`)) return `${d}/DESIGN.md`
  return file.startsWith('world/') ? 'server/DESIGN.md' : 'crates/kernel/DESIGN.md'
}

/** `a/b/*` is files right in a/b, `a/**` everything below a, a plain path itself. */
const matches = (glob, file) => {
  const re = glob.split(/(\*\*|\*)/).map((p) => (p === '**' ? '.*' : p === '*' ? '[^/]*' : p.replace(/[.+?^${}()|[\]\\]/g, '\\$&'))).join('')
  return new RegExp(`^${re}$`).test(file)
}
const capOf = (caps, file) => { for (const [glob, cap] of Object.entries(caps)) if (matches(glob, file)) return cap; return null }

/** A line that names the build step that brought the code beside it: "since S5a", "R4c's pick 3". */
const STEP = '(?:HT\\d|H\\d[a-c]?|S\\d[a-f]?|R\\d[a-c]?|B\\d+[a-c]?|C\\d+[a-c]?|D\\d|A\\d+|G\\d+)'
const STORY = new RegExp(`\\b(?:since|until|before|built at|steps?)\\s+${STEP}\\b|\\b${STEP}'s\\s+(?:own\\s+)?(?:pick|amend|review|recheck)`, 'i')

/** A line of code whose text names a stage of the build. A line that is only a comment is no message. */
const STAGE = /^(?!\s*(?:\/\/|\/?\*)).*["'`].*\bslice \d/

/** Lines that are code: not blank, not only a comment. */
const codeLines = (text) => {
  let n = 0, block = false
  for (const raw of text.split('\n')) {
    const l = raw.trim()
    if (block) { if (l.includes('*/')) block = false; continue }
    if (l === '' || l.startsWith('//')) continue
    if (l.startsWith('/*')) { block = !l.includes('*/'); continue }
    n++
  }
  return n
}

const check = (root, files, conf) => {
  const errors = [], now = {}
  const read = (f) => fs.readFileSync(path.join(root, f), 'utf8')
  const holds = (file, size, cap, unit) => {
    const own = conf.over?.[file]
    const most = own === undefined ? cap : Math.max(own, cap)
    if (size > cap) now[file] = size
    if (size > most) errors.push(`${file}: ${size} ${unit}, over its cap of ${most}: cut it or split it${own === undefined ? '' : ' (it may shrink, never grow)'}`)
  }
  for (const f of files) {
    const page = f.endsWith('.md') ? capOf(conf.pages, f) : null
    if (page !== null) holds(f, Math.ceil(Buffer.byteLength(read(f)) / 1024), page, 'KB')
    const source = /\.(rs|ts|mjs)$/.test(f) ? capOf(conf.files, f) : null
    if (source !== null) holds(f, read(f).split('\n').length - 1, source, 'lines')
  }
  for (const [tree, cap] of Object.entries(conf.trees)) {
    const lines = files.filter((f) => /\.(rs|ts|mjs)$/.test(f) && matches(tree, f)).reduce((n, f) => n + codeLines(read(f)), 0)
    if (lines === 0) errors.push(`tidy.json: no code under ${tree}`)
    if (lines > cap) errors.push(`${tree}: ${lines} lines of code, over its cap of ${cap}: take out as much as you add, or give the reason to raise it`)
  }

  const story = files.filter((f) => /\.(rs|ts|mjs|sh|py)$/.test(f) && !conf.unread.some((g) => matches(g, f)))
    .reduce((n, f) => n + read(f).split('\n').filter((l) => STORY.test(l)).length, 0)
  if (story > conf.story) errors.push(`${story} lines of code name the build step that brought them, over the ${conf.story} left: say why the code is so, and leave when to git`)
  for (const f of files.filter((f) => conf.ships.some((g) => matches(g, f)))) {
    read(f).split('\n').forEach((l, i) => { if (STAGE.test(l)) errors.push(`${f}:${i + 1}: a message names a stage of the build: say what is not built yet`) })
  }

  const known = new Set(files), dirs = new Set()
  for (const f of files) for (let d = path.posix.dirname(f); d !== '.'; d = path.posix.dirname(d)) dirs.add(d)
  const sections = {}
  const has = (page, section) => {
    if (sections[page] === undefined) sections[page] = known.has(page) ? new Set([...read(page).matchAll(/^#+ (\d+(?:\.\d+)*)\.? /gm)].map((m) => m[1])) : new Set()
    return sections[page].has(section)
  }
  for (const f of files) {
    if (!/\.(md|rs|ts|mjs)$/.test(f) || conf.unread.some((g) => matches(g, f))) continue
    const lines = read(f).split('\n')
    if (f.endsWith('.md')) lines.forEach((line, i) => {
      for (const m of line.matchAll(/\]\(([^)\s#]+)(?:#[^)\s]*)?\)/g)) {
        if (/^[a-z]+:/.test(m[1])) continue
        const to = path.posix.normalize(path.posix.join(path.posix.dirname(f), decodeURI(m[1]))).replace(/\/$/, '')
        if (to !== '.' && !known.has(to) && !dirs.has(to)) errors.push(`${f}:${i + 1}: links to ${m[1]}, which is not there`)
      }
    })
    // A pointer may run over a line's end, so the lines are read as one, without their comment marks.
    const starts = []
    let text = ''
    for (const line of lines) { starts.push(text.length); text += line.replace(/^\s*(?:\/\/[/!]?|\*|#)?\s*/, '') + ' ' }
    for (const m of text.matchAll(/((?:[\w-]+\/)+)?\b(SHELL|SURFACE|HEAL|SHAPES|RECORDER|ROWSTORE|DESIGN)(?:\.md)?(?:\]\(([^)]*)\))? (\d+(?:\.\d+)*)/g)) {
      const [, folder, word, link, section] = m, named = `${folder}${word}.md`
      const linked = link && path.posix.normalize(path.posix.join(path.posix.dirname(f), link.replace(/#.*/, '')))
      // "debug/DESIGN.md 2.5" is that page's; a bare "DESIGN 2.5" is read from where it stands; "the client's DESIGN 2.5" in another folder is right too.
      const pages = PAGES[word] ? [PAGES[word]] : known.has(linked) ? [linked] : known.has(named) ? [named] : [designOf(f, known), ...DESIGNS]
      if (!pages.some((p) => has(p, section))) errors.push(`${f}:${starts.filter((at) => at <= m.index).length}: points at ${word} ${section}, a section ${pages[0]} does not have`)
    }
  }
  return { errors, now, story }
}

const gitFiles = (root) => execFileSync('git', ['-C', root, 'ls-files', '-co', '--exclude-standard', '-z'], { maxBuffer: 1 << 28, encoding: 'utf8' })
  .split('\0').filter((f) => f && fs.existsSync(path.join(root, f)))

if (process.argv.includes('--selftest')) {
  const clean = { 'A.md': '[b](b/C.md) and [dir](b)\n', 'b/C.md': 'short\n', 'crates/kernel/DESIGN.md': '## 1. One\n### 1.2 Two\n', 'src/a.ts': '// DESIGN 1.2\nconst a = 1\n' }
  const conf = { pages: { '**': 1 }, files: { 'src/*': 5 }, trees: { 'src/**': 3 }, story: 0, unread: [], ships: ['src/*'], over: {} }
  const plants = [
    ['a page past its cap', { 'A.md': 'x'.repeat(1025) }, {}, /A\.md: 2 KB, over/],
    ['a file past its cap', { 'src/a.ts': '//\n'.repeat(6) + 'a\n' }, {}, /src\/a\.ts: 7 lines, over/],
    ['a tree past its cap', { 'src/b.ts': 'a\nb\nc\n' }, {}, /src\/\*\*: 4 lines of code, over/],
    ['a file grown past its own number', { 'src/a.ts': '//\n'.repeat(8) + 'a\n' }, { over: { 'src/a.ts': 8 } }, /9 lines, over its cap of 8/],
    ['a dead link', { 'A.md': '[b](b/D.md)\n' }, {}, /links to b\/D\.md/],
    ['a section that is gone, over a line end', { 'src/a.ts': '// see DESIGN\n// 1.3\nconst a = 1\n' }, {}, /a\.ts:1: points at DESIGN 1\.3/],
    ['a build step named', { 'src/a.ts': '// as it is since S5a\nconst a = 1\n' }, {}, /1 lines of code name the build step/],
    ['a build step\'s pick named', { 'src/a.ts': '// two layers (R4c\'s pick 3)\nconst a = 1\n' }, {}, /1 lines of code name the build step/],
    ['a stage named in a message', { 'src/a.ts': '// slice 1 has one\nconst a = `none in slice 1a`\n' }, {}, /a\.ts:2: a message names a stage/],
    ['a section that only another page has', { 'b/DESIGN.md': '## 1. One\n', 'src/a.ts': '// b/DESIGN.md 1.2\nconst a = 1\n' }, {}, /points at DESIGN 1\.2, a section b\/DESIGN\.md/],
    ['a section that is gone', { 'src/a.ts': '// DESIGN 1.3\nconst a = 1\n' }, {}, /points at DESIGN 1\.3/],
  ]
  const bad = []
  const run = (tree, over) => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'tidy-'))
    for (const [f, text] of Object.entries(tree)) { fs.mkdirSync(path.dirname(path.join(dir, f)), { recursive: true }); fs.writeFileSync(path.join(dir, f), text) }
    try { return check(dir, Object.keys(tree), { ...conf, ...over }).errors } finally { fs.rmSync(dir, { recursive: true }) }
  }
  if (run(clean, {}).length) bad.push(`the clean tree fails: ${run(clean, {})[0]}`)
  for (const [name, change, over, want] of plants) {
    const errors = run({ ...clean, ...change }, over)
    if (errors.length !== 1 || !want.test(errors[0])) bad.push(`${name}: ${errors.join(' / ') || 'not caught'}`)
  }
  for (const b of bad) console.log(`  - ${b}`)
  console.log(bad.length ? 'FAILED tidy selftest' : `ok tidy selftest: ${plants.length} of ${plants.length} plants caught`)
  process.exit(bad.length ? 1 : 0)
}

const confFile = path.join(here, 'tools/tidy.json')
const conf = JSON.parse(fs.readFileSync(confFile, 'utf8'))
const { errors, now, story } = check(here, gitFiles(here), conf)
if (process.argv.includes('--lower')) {
  const over = {}
  const up = (f) => { const step = f.endsWith('.md') ? 5 : 50; return Math.ceil(now[f] / step) * step }
  for (const [f, n] of Object.entries(conf.over)) if (now[f] !== undefined) over[f] = Math.min(n, up(f))
  const text = fs.readFileSync(confFile, 'utf8')
  const block = Object.entries(over).map(([f, n]) => `\n    ${JSON.stringify(f)}: ${n}`).join(',')
  fs.writeFileSync(confFile, text.replace(/"story": \d+/, `"story": ${Math.min(conf.story, story)}`).replace(/"over": \{[^}]*\}/, `"over": {${block}${block && '\n  '}}`))
}
for (const e of errors.slice(0, 80)) console.log(`  - ${e}`)
if (errors.length > 80) console.log(`  ... and ${errors.length - 80} more`)
console.log(errors.length ? `FAILED tidy: ${errors.length} problem${errors.length === 1 ? '' : 's'}` : `ok tidy: ${Object.keys(conf.over).length} files still past their cap, none grown`)
process.exit(errors.length ? 1 : 0)
