// The dashboard (world/dash.ts; spec/RECORDER.md 2.11), on small files of seed lines written in a
// temporary folder: the counts with a red line among green ones, the chaos in words, a red seed's
// two commands, the same bytes twice, a page with nothing from outside, the box, and the copies of
// `FullConfig` held to crates/sim: its fields, the module's world index and each configuration's names.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { HEAL, WORLDS, chaos, read } from '../dash.ts'
import { CONFIG, CONFIGS, MODULE_WORLDS, ROOT, namesOf } from '../wasm.ts'

const DASH = path.join(ROOT, 'world', 'dash.ts')
const line = (c: string, seed: number, heal: number, lost = 40): string => `${c} ${seed} ${1000 + seed} ${'0123456789abcdef'} heal ${heal} crashes 2 cuts 1 lost ${lost} gains 9`
const RED4 = 'FAIL world base seed 4 tick 120: monitor: a <b>row</b> & "more"'

/** A folder of seed lines: `base` with a red seed, a repeat, a gap and a stray line; `solo` green; a summary that must not be read. */
const fixture = (): string => {
  const dir = mkdtempSync(path.join(os.tmpdir(), 'fero-dash-'))
  writeFileSync(path.join(dir, 'base.txt'), [line('base', 1, 10, 30), line('base', 2, 30), line('base', 3, 20), RED4, line('base', 2, 30), 'not a seed line', line('base', 7, 40, 50), ''].join('\n'))
  writeFileSync(path.join(dir, 'solo.txt'), [line('solo', 1, 5), line('solo', 2, 6), 'ok world: solo seeds 1..2, 2 green, typescript clients', ''].join('\n'))
  writeFileSync(path.join(dir, 'summary.txt'), `${line('base', 9, 1)}\n`)
  return dir
}
const run = (...argv: string[]): { code: number | null, out: string, err: string } => {
  const r = spawnSync(process.execPath, [DASH, ...argv], { encoding: 'utf8' })
  return { code: r.status, out: r.stdout, err: r.stderr }
}

test('the counts: green, red, a repeat, a gap and a stray line, and a folder\'s other files left unread', () => {
  const r = run(fixture())
  assert.equal(r.code, 1, 'a red seed exits 1')
  const out = r.out.split('\n')
  assert.equal(out[0], 'dash: 2 configurations, 7 seeds run, 6 green, 1 red, 0 runs red; 2 files read, 1 lines skipped that are not seed lines')
  assert.ok(out.includes('base: 5 seeds run (1 to 7), 4 green, 1 red; 2 seeds of that span have no line; 1 lines repeat a seed'))
  assert.ok(out.includes('solo: 2 seeds run (1 to 2), 2 green, 0 red'))
  // heal over the green seeds 10, 30, 20, 40: the middle of four is the lower of the two middle ones.
  assert.ok(out.includes('    heal          10      20      40 (seed 7)'))
  assert.ok(out.includes('    lost          30      40      50 (seed 7)'))
  assert.ok(out.includes('  the run said: ok world: solo seeds 1..2, 2 green, typescript clients'))
  assert.equal(run(path.join(fixture(), 'solo.txt')).code, 0, 'green alone exits 0')
  assert.equal(run().code, 2)
  assert.equal(run(path.join(fixture(), 'summary.txt'), '--html').code, 2)
})

test('a red line wins over a green one for the same seed, in either order; a run\'s red is its configuration\'s', () => {
  const red = 'FAIL world crash seed 3 at its end: monitor: porcupine: x'
  for (const lines of [[line('crash', 3, 1), red], [red, line('crash', 3, 1)]]) {
    const c = read([lines.join('\n')]).confs[0]
    assert.equal(c?.seeds.get(3)?.red, true)
    assert.equal(c?.repeats, 1)
  }
  const r = read(['FAIL reach cut: (g) at 0', 'FAIL world methods: CL7 counts no still call in 3 seeds', 'FAIL world nosuch seed 1 tick 2: x', 'FAIL world cut seed 2 weird 7: boom', 'not a seed line'])
  assert.deepEqual(r.confs.map((c) => [c.name, c.runReds.length]), [['methods', 1], ['cut', 1]])
  assert.deepEqual(r.strays, ['FAIL world nosuch seed 1 tick 2: x', 'FAIL world cut seed 2 weird 7: boom'], 'a FAIL line of no form known is a red, never a skipped line')
  assert.equal(r.skipped, 1)
  const after = read([line('base', 4, 1), 'FAIL world base seed 5 after tick 9: x']).confs[0]
  assert.equal(after?.seeds.get(5)?.red, true, 'a red inside a step, after its tick')
})

test('a run red, or a red that names no configuration, is never called green, and the exit is 1', () => {
  const dir = mkdtempSync(path.join(os.tmpdir(), 'dash-'))
  writeFileSync(path.join(dir, 'cut.txt'), `${line('cut', 1, 1)}\nFAIL reach cut: (g) at 0\n`)
  const one = run(dir)
  assert.equal(one.code, 1)
  assert.match(one.out, /^cut: 1 seeds run \(1 to 1\), 1 green, 0 red, and the run is red$/m)
  writeFileSync(path.join(dir, 'cut.txt'), `${line('cut', 1, 1)}\nFAIL world cut seed 2 weird 7: boom\n`)
  const two = run(dir)
  assert.equal(two.code, 1)
  assert.match(two.out, /^dash: .*, 1 runs red; .*\n  a red that names no configuration: FAIL world cut seed 2 weird 7: boom$/m)
})

test('a red seed\'s two commands, to keep its trace and to view it', () => {
  const out = run(fixture()).out.split('\n')
  const at = out.indexOf(`    ${RED4}`)
  assert.ok(at > 0, 'the red line is printed whole')
  assert.equal(out[at + 1], '      keep: node world/run.ts --config base --seeds 4..4 --keep target/world/keep')
  assert.equal(out[at + 2], '      view: node world/view.ts target/world/keep/base-4')
})

test('the chaos in words, for base and solo', () => {
  const base = chaos('base'), solo = chaos('solo')
  assert.equal(base[0], '400 ticks of chaos, a tick 1 ms of world time. Then the heal: every cut ends, every server down comes back, and calm ticks run, at most 4300, until the world settles.')
  assert.equal(base[1], 'In 2 % of ticks a server, drawn at random, crashes and stays down 3 to 12 ticks.')
  assert.equal(base[2], 'In 2 % of ticks a server\'s links are cut for 5 to 14 ticks.')
  assert.equal(base[3], '5 % of messages between servers are lost, and 2 % of messages to or from a client.')
  assert.equal(base[4], 'A message takes 1 to 3 ticks.')
  assert.match(base[6] ?? '', /^Once a seed, client 1 sends six bad frames/)
  assert.deepEqual(solo.slice(1, 5), ['In 2 % of ticks a server, drawn at random, crashes and stays down 3 to 12 ticks.', 'No server\'s links are cut.', 'No message is lost.', 'A message takes 1 tick.'])
  assert.equal(solo[6], 'No scripted frames.')
  assert.equal(chaos('crash')[1], 'In 6 % of ticks a server, drawn at random, crashes and stays down 3 to 12 ticks.')
  assert.deepEqual(chaos('lapse'), chaos('base'), 'lapse runs base\'s world')
  assert.deepEqual(chaos('reads'), chaos('disk'), 'reads runs disk\'s world')
  assert.deepEqual(chaos('checked'), chaos('methods'), 'checked runs methods\'s world')
  for (const c of ['methods', 'shared-root'] as const) assert.match(chaos(c)[0] ?? '', new RegExp(`at most ${HEAL.methods},`), `${c} heals as long as its own heal allows`)
})

test('the same input gives the same bytes, as text and as a page; the page has nothing from outside', () => {
  const dir = fixture(), a = path.join(dir, 'a.html'), b = path.join(dir, 'b.html')
  const one = run(dir, '--html', a), two = run(dir, '--html', b)
  assert.equal(one.out, two.out)
  const page = readFileSync(a, 'utf8')
  assert.equal(page, readFileSync(b, 'utf8'))
  assert.doesNotMatch(page, /http/i)
  assert.doesNotMatch(page, /\bsrc\s*=|<link|@import|url\(/i)
  assert.equal(page.split('</script>').length, 3, 'two scripts, and no line read ends one')
  assert.ok(page.includes('a &lt;b&gt;row&lt;/b&gt; &amp; &quot;more&quot;'), 'the red line escaped in the page')
  assert.ok(page.includes('a \\u003cb\\u003erow\\u003c/b\\u003e \\u0026'), 'and in its data')
})

/** The box (pick 10), its script run on a small stand-in for the page's elements. */
test('the box shows a typed seed\'s line, its words, its chaos and its commands', () => {
  const dir = fixture(), file = path.join(dir, 'p.html')
  run(dir, '--html', file)
  const page = readFileSync(file, 'utf8')
  const data = /<script type="application\/json" id="data">(.*?)<\/script>/s.exec(page)?.[1] ?? ''
  const script = /<script>(.*?)<\/script>/s.exec(page)?.[1] ?? ''
  interface El { textContent: string, value: string, kids: El[], on: Map<string, () => void>, appendChild(e: El): El, replaceChildren(): void, addEventListener(k: string, f: () => void): void }
  const el = (): El => ({ textContent: '', value: '', kids: [], on: new Map(),
    appendChild(e) { this.kids.push(e); return e }, replaceChildren() { this.kids = [] }, addEventListener(k, f) { this.on.set(k, f) } })
  const els: Record<string, El> = { data: { ...el(), textContent: data }, c: el(), s: el(), o: el() }
  const all = (e: El): string => [e.textContent, ...e.kids.map(all)].filter((t) => t !== '').join('\n')
  new Function('document', script)({ getElementById: (id: string) => els[id], createElement: el })
  const show = (c: string, s: string): string => {
    (els['c'] as El).value = c;
    (els['s'] as El).value = s;
    (els['s'] as El).on.get('input')?.()
    return all(els['o'] as El)
  }
  const two = show('base', '2')
  assert.ok(two.includes(`Green: seed 2 of base.\n${line('base', 2, 30)}`))
  assert.ok(two.includes('heal 30: calm ticks after the chaos'))
  assert.ok(two.includes('gains 9: times a copy became'))
  assert.ok(two.includes('In 2 % of ticks a server\'s links are cut for 5 to 14 ticks.'))
  assert.ok(two.includes('node world/run.ts --config base --seeds 2..2 --keep target/world/keep\nnode world/view.ts target/world/keep/base-2'))
  assert.ok(show('base', '4').includes(`Red: seed 4 of base.\n${RED4}`))
  assert.ok(show('base', '5').includes('No line was read for seed 5 of base.'))
  assert.ok(show('solo', '1').includes('No server\'s links are cut.'))
  assert.equal(show('base', 'x'), 'Type a seed number.')
})

/**
 * Reads the `FullConfig` consts of crates/sim/src/full.rs, full_machines.rs, full_credit.rs, full_root.rs and full_far.rs as values: the subset of Rust they are written in;
 * and `FullConfig::names()`'s arms, how many fewer names than servers each kind of change runs under.
 */
const rustConfigs = (): { all: string[], worlds: Record<string, unknown>, fewer: Record<string, number> } => {
  const src = ['full.rs', 'full_machines.rs', 'full_credit.rs', 'full_root.rs', 'full_far.rs'].map((f) => readFileSync(path.join(ROOT, 'crates', 'sim', 'src', f), 'utf8')).join('\n').replace(/\/\/.*$/gm, '')
  const flow = readFileSync(path.join(ROOT, 'crates', 'flow', 'src', 'lib.rs'), 'utf8')
  const num = (t: string): number => t.split('<<').map((x) => Number(x.trim().replace(/_/g, ''))).reduce((a, b) => a * 2 ** b)
  const consts: Record<string, Record<string, unknown>> = {}
  const worlds: Record<string, unknown> = {}
  for (const m of src.matchAll(/pub const (\w+): FullConfig =\s*FullConfig \{/g)) {
    const toks = src.slice((m.index ?? 0) + m[0].length).match(/\.\.|<<|[{}[\],:&.]|"[^"]*"|\d[\d_]*|[A-Za-z_]\w*(?:::\w+)*/g) ?? []
    let k = 0
    const next = (): string => toks[k++] ?? ''
    const value = (): unknown => {
      const t = next()
      if (t === '&' && next() === '[') {
        const out: string[] = []
        for (let s = next(); s !== ']'; s = next()) if (s !== ',') out.push(JSON.parse(s) as string)
        return out
      }
      if (t.startsWith('"')) return JSON.parse(t)
      if (/^\d/.test(t)) return toks[k] === '<<' ? num(`${t} << ${(k++, next())}`) : num(t)
      if (t === 'true' || t === 'false') return t === 'true'
      if (t === 'None') return null
      if (t === 'Some') return value()
      if (t.startsWith('Changes::')) return t.slice(9).toLowerCase()
      if (toks[k] === '{') return (k++, struct())
      const f = t.startsWith('kernel::flow::') ? new RegExp(`pub const ${t.slice(14)}: u64 = ([^;]+);`).exec(flow) : null
      if (f === null) throw new Error(`full.rs: what is ${t}?`)
      return num(f[1] as string)
    }
    const struct = (): Record<string, unknown> => {
      let base: Record<string, unknown> = {}
      const own: Record<string, unknown> = {}
      for (let t = next(); t !== '}'; t = next()) {
        if (t === ',') continue
        if (t === '..') {
          base = consts[next().replace('FullConfig::', '')] ?? {}
          if (toks[k] === '.') base = base[(k++, next())] as Record<string, unknown>
        } else if (next() === ':') own[t] = value()
        else throw new Error(`full.rs: ${t} is not a field`)
      }
      return { ...base, ...own }
    }
    const c = struct()
    consts[m[1] as string] = c
    worlds[c['name'] as string] = c
  }
  const all = /pub const ALL: [^=]+=\s*\[([^\]]*)\]/.exec(src)?.[1] ?? ''
  const fewer: Record<string, number> = {}
  const arms = /pub const fn names\(&self\) -> u32 \{\s*match self\.changes \{([^}]*)\}/.exec(src)?.[1] ?? ''
  for (const a of arms.matchAll(/([\w:|\s]+?)=>[\s{]*self\.servers(?:\s*-\s*(\d+))?\s*(?:,|$)/g)) {
    for (const c of (a[1] ?? '').matchAll(/Changes::(\w+)/g)) fewer[(c[1] as string).toLowerCase()] = Number(a[2] ?? 0)
  }
  return { all: [...all.matchAll(/Self::(\w+)/g)].map((x) => consts[x[1] as string]?.['name'] as string), worlds, fewer }
}

test('the copy of FullConfig is full.rs\'s, field for field, as are the module\'s world index and the names; the heal is runner.ts\'s', () => {
  const rust = rustConfigs()
  assert.equal(rust.all.length, 24)
  assert.deepEqual(Object.keys(WORLDS), rust.all, 'the same worlds, in the same order')
  assert.deepEqual(MODULE_WORLDS, rust.all, 'the module\'s worlds, by index, are FullConfig::ALL')
  for (const name of rust.all) assert.deepEqual(WORLDS[name], rust.worlds[name], `world ${name}`)
  for (const c of CONFIGS) assert.ok(WORLDS[CONFIG[c].world ?? c] !== undefined, `configuration ${c} has a world`)
  for (const c of CONFIGS) {
    const w = rust.worlds[CONFIG[c].world ?? c] as { servers: number, changes: string }
    assert.equal(namesOf(c), w.servers - (rust.fewer[w.changes] ?? Number.NaN), `configuration ${c} runs under FullConfig::names() names`)
  }
  const runner = readFileSync(path.join(ROOT, 'world', 'runner.ts'), 'utf8')
  const heal = (name: string): number => Number(new RegExp(`^const ${name} = ([\\d_]+)$`, 'm').exec(runner)?.[1]?.replace(/_/g, ''))
  assert.deepEqual(HEAL, { typescript: heal('HEAL_TICKS'), methods: heal('METHODS_HEAL_TICKS') })
})
