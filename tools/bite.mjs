#!/usr/bin/env node
// Every rule marked in TypeScript must bite: switched off, some test goes red.
//
//   node tools/bite.mjs [client|server|derive]... [id ...]     all three parts, or the parts and ids named
//
// For each part it runs the tests with every rule on, which must be green, then takes each id the
// part's code marks (tools/rule-scan.mjs finds them) and runs test files with it switched off
// (RULE_OFF=<id>:ts, each file in its own process) until one goes red. The files that name the id
// run first. It ends "ok bite" or "FAIL bite", naming each id whose tests stay green and each whose
// marker no test reached.
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { spawn } from 'node:child_process'
import { fileURLToPath } from 'node:url'
import { scan } from './rule-scan.mjs'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const ENV = path.join(root, 'client/src/rule-env.ts')

const PARTS = {
  // The clocks' rules sit in the client's world.ts and the server's tests hold them.
  client: { code: 'client/src', tests: 'client/test', not: ['world.2', 'world.5'] },
  // `also`: marked in the client's code, which a handler's write runs too.
  server: { code: 'server', tests: 'server/test', not: [], also: ['world.2', 'world.5', 'field-records.2', 'write-surface.4'] },
  derive: { code: 'server/derive', tests: 'server/derive/test', not: [] },
}
/**
 * Files that start real processes or servers: they are slow, and `gates.mjs` runs this beside
 * cargo, which may be building the addon they load.
 */
const real = (name, text) => name === 'spawn.test.ts' || text.includes("from './real.ts'")

const partOf = (file) => file.startsWith('server/derive/') ? 'derive' : file.split('/')[0]
const idsOf = (part) => {
  const { code, not, also = [] } = PARTS[part]
  const marked = scan([path.join(root, code)]).filter((s) => partOf(path.relative(root, s.file)) === part).map((s) => s.id)
  return [...new Set([...marked, ...also])].filter((id) => !not.includes(id) && !id.startsWith('test.')).sort()
}
const testsOf = (part) => {
  const dir = path.join(root, PARTS[part].tests)
  return fs.readdirSync(dir).filter((f) => f.endsWith('.test.ts'))
    .map((f) => ({ name: f, file: path.join(dir, f), text: fs.readFileSync(path.join(dir, f), 'utf8') }))
    .filter((t) => !real(t.name, t.text))
}

/** One file's run: null when green, else what went red. */
const run = (test, off, hit) => new Promise((done) => {
  const env = { ...process.env, RULE_HIT_FILE: hit }
  delete env.RULE_OFF
  if (off !== null) env.RULE_OFF = `${off}:ts`
  const child = spawn(process.execPath, ['--experimental-strip-types', '--no-warnings', '--import', ENV, '--test', test.file], { env, timeout: 120_000, stdio: ['ignore', 'pipe', 'ignore'] })
  let out = ''
  child.stdout.on('data', (d) => { out += d })
  child.on('close', (code, signal) => {
    if (signal !== null) return done(`${test.name} (timed out)`)
    if (code === 0) return done(null)
    const count = (what) => Number(new RegExp(`^# ${what} (\\d+)`, 'm').exec(out)?.[1] ?? 0)
    const said = [count('fail') > 0 ? `${count('fail')} failed` : '', count('cancelled') > 0 ? `${count('cancelled')} never ended` : ''].filter(Boolean)
    done(`${test.name} (${said.join(', ') || `exit ${code}`})`)
  })
})

/** Runs each job, `width` at a time. */
const each = async (jobs, work) => {
  const left = [...jobs]
  await Promise.all(Array.from({ length: Math.max(2, os.availableParallelism()) }, async () => { while (left.length > 0) await work(left.shift()) }))
}

const args = process.argv.slice(2)
const parts = args.filter((a) => a in PARTS)
const asked = args.filter((a) => !(a in PARTS))
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'bite-'))
let bad = 0, all = 0
try {
  for (const part of parts.length > 0 ? parts : Object.keys(PARTS)) {
    const tests = testsOf(part)
    const ids = idsOf(part).filter((id) => asked.length === 0 || asked.includes(id))
    if (ids.length === 0) continue
    all += ids.length
    const red = []
    await each(tests, async (t) => { const r = await run(t, null, path.join(tmp, 'clean')); if (r !== null) red.push(r) })
    if (red.length > 0) { console.log(`${part}: red with every rule on: ${red.join(', ')}`); bad += ids.length; continue }
    const said = new Map()
    await each(ids, async (id) => {
      const names = (t) => (t.text.includes(id) ? 0 : 1)
      const hit = path.join(tmp, `${part}-${id}`)
      for (const t of [...tests].sort((a, b) => names(a) - names(b))) {
        const r = await run(t, id, hit)
        if (r === null) continue
        if (fs.existsSync(hit)) return said.set(id, `red: ${r}`)
        // Red with its marker never reached: not the rule's doing, and no reading of it either.
        bad++
        return said.set(id, `NO READING: ${r}, its marker not reached`)
      }
      bad++
      said.set(id, fs.existsSync(hit) ? 'GREEN' : 'GREEN: no test reached its marker')
    })
    console.log(part)
    for (const id of ids) console.log(`  ${id.padEnd(20)} ${said.get(id)}`)
  }
} finally { fs.rmSync(tmp, { recursive: true, force: true }) }
if (all === 0) { console.log(`FAIL bite: no marked id among ${asked.join(', ')}`); process.exit(1) }
console.log(bad > 0 ? `FAIL bite: ${bad} of ${all} ids do not bite` : `ok bite: ${all} of ${all} ids go red`)
process.exit(bad > 0 ? 1 : 0)
