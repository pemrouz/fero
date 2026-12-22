// The deriver's switch-off check (server/derive/DESIGN.md 6.1 pick 11, 6.2 pick 8, 6.3 pick
// 11): runs the tests in server/derive/test/ once with every rule on, which must be green, then
// once per id issue.ts, marks.ts, derive.ts and reader.ts mark under RULE_OFF=<id>:ts, each file in a
// process of its own with the client's rule-env.ts loaded first. An id bites when some test goes red with it switched off.
// It names each id whose run stays green, and each whose marker no test reached.
//
//   node --experimental-strip-types server/test/derive-bite.ts [id ...]
//
// It ends `ok bite: N of N ids go red` or `FAIL bite`. It sits in server/test/, not beside the
// tests, since it starts processes, which the clock lint refuses in every other server folder.
import { spawnSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const here = path.dirname(fileURLToPath(import.meta.url))
const env = path.resolve(here, '../../client/src/rule-env.ts')
const FILES = ['issue', 'marks', 'loop'].map((f) => path.resolve(here, '../derive/test', `${f}.test.ts`))

/** The ids of the deriver page's 4.1 that R1's issue.ts, R2's marks.ts and R3's derive.ts hold, and GC's two. */
export const IDS = [
  'derive-loop.3', 'derive-loop.4', 'derive-loop.5', 'joined-slots.1', 'srchi-marks.9', 'srchi-marks.10',
  'derive-loop.1', 'joined-slots.2', 'srchi-marks.11',
  'derive-loop.2', 'derive-loop.6', 'derive-loop.7', 'derive-loop.8', 'derive-loop.9',
  // Slice 2's GC: derive.ts and reader.ts (spec/HEAL.md 4).
  'subscribe.21', 'subscribe.22',
]

/** One file's run: its failed tests, or a note when it timed out or ended with no count. */
const run = (file: string, off: string | null, hit: string): string | null => {
  const vars: NodeJS.ProcessEnv = { ...process.env, RULE_HIT_FILE: hit }
  delete vars.RULE_OFF
  if (off !== null) vars.RULE_OFF = `${off}:ts`
  const r = spawnSync(process.execPath, ['--experimental-strip-types', '--no-warnings', '--import', env, file], { env: vars, encoding: 'utf8', timeout: 120_000 })
  if (r.signal !== null) return `${path.basename(file)} timed out`
  if (r.status === 0) return null
  const failed = Number(/^# fail (\d+)/m.exec(r.stdout)?.[1] ?? 0)
  const cancelled = Number(/^# cancelled (\d+)/m.exec(r.stdout)?.[1] ?? 0)
  const what = [failed > 0 ? `${failed} failed` : '', cancelled > 0 ? `${cancelled} never ended` : ''].filter((x) => x !== '')
  return `${path.basename(file)} (${what.length > 0 ? what.join(', ') : `exit ${r.status}`})`
}

const main = (): void => {
  const asked = process.argv.slice(2)
  const ids = asked.length > 0 ? asked : IDS
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'bite-'))
  const clean = FILES.map((f) => run(f, null, path.join(tmp, 'clean'))).filter((x) => x !== null)
  if (clean.length > 0) {
    console.log(`FAIL bite: red with every rule on: ${clean.join(', ')}`)
    process.exit(1)
  }
  let bad = 0
  for (const id of ids) {
    const hit = path.join(tmp, `hit-${id}`)
    const red = FILES.map((f) => run(f, id, hit)).filter((x) => x !== null)
    const reached = fs.existsSync(hit)
    if (red.length === 0 || !reached) bad++
    console.log(`  ${id.padEnd(16)} ${red.length > 0 ? `red: ${red.join(', ')}` : 'GREEN'}${reached ? '' : '; its marker was never reached'}`)
  }
  fs.rmSync(tmp, { recursive: true, force: true })
  if (bad > 0) {
    console.log(`FAIL bite: ${bad} of ${ids.length} ids do not bite`)
    process.exit(1)
  }
  console.log(`ok bite: ${ids.length} of ${ids.length} ids go red`)
}

if (process.argv[1] !== undefined && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main()
