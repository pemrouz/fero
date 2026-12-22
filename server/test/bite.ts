// The main thread's switch-off check (server/DESIGN.md 2.10, as built at S5): runs J-turn,
// J-open, their own-ask rows of S5a (own.test.ts), J11's tests and, since S7a, J-run and the
// hand-in's golden rows, since S6 J-backing, and since slice 4's A1 the config reader's tables
// (config.test.ts), once with every rule on, which must be
// green, then once per id the
// turn and the open hold under RULE_OFF=<id>:ts, each file in a process of its own with the
// client's rule-env.ts loaded first. An id bites when some test goes red with it switched off.
// It names each id whose run stays green, and each whose marker no test reached.
//
//   node --experimental-strip-types server/test/bite.ts [id ...]
//
// It ends `ok bite: N of N ids go red` or `FAIL bite`. It sits in server/test/, since it starts
// processes, which the clock lint refuses in every other server folder.
import { spawnSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const here = path.dirname(fileURLToPath(import.meta.url))
const env = path.resolve(here, '../../client/src/rule-env.ts')
const FILES = ['turn', 'open', 'own', 'sources', 'run', 'hand', 'backing', 'config'].map((f) => path.resolve(here, `${f}.test.ts`))

/**
 * The ids of the server page's 4.2 that S5's main.ts, open.ts and world.ts's sources hold (J5 to
 * J11, J13), S7a's run.ts (J1, J2), S7b's (J3, J4) and S6's backing.ts (J14, J15: `data` 5's ids,
 * their halves here), since slice 4's A1 config.ts's three (spec/SURFACE.md 5.7), and since A2's
 * batches run.ts's half of `writer-judging.6` and a handler's `field-records.2` (5.8 picks 10 and 11),
 * and since A8 a handler's `write-surface.4` (5.10 pick 1).
 */
export const IDS = ['open.1', 'open.2', 'open.6', 'open.8', 'fault.1', 'world.1', 'world.2', 'main-wake.1', 'methods.2', 'methods.10', 'writer-judging.10', 'stream-numbers.15', 'data-backing.5', 'data-backing.3', 'config-cascade.1', 'config-cascade.2', 'config-cascade.3',
  'writer-judging.6', 'field-records.2', 'write-surface.4']

/** One file's run: its failed tests, or a note when it timed out or ended with no count. */
const run = (file: string, off: string | null, hit: string): string | null => {
  const vars: NodeJS.ProcessEnv = { ...process.env, RULE_HIT_FILE: hit }
  delete vars.RULE_OFF
  if (off !== null) vars.RULE_OFF = `${off}:ts`
  const r = spawnSync(process.execPath, ['--experimental-strip-types', '--no-warnings', '--import', env, '--test', file], { env: vars, encoding: 'utf8', timeout: 120_000 })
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
    console.log(`  ${id.padEnd(14)} ${red.length > 0 ? `red: ${red.join(', ')}` : 'GREEN'}${reached ? '' : '; its marker was never reached'}`)
  }
  fs.rmSync(tmp, { recursive: true, force: true })
  if (bad > 0) {
    console.log(`FAIL bite: ${bad} of ${ids.length} ids do not bite`)
    process.exit(1)
  }
  console.log(`ok bite: ${ids.length} of ${ids.length} ids go red`)
}

if (process.argv[1] !== undefined && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main()
