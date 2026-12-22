// Gate 20 for steps C4 and C5 (client DESIGN 5.6; 2.12 pick 12, 2.14 pick 19): runs their tests
// once with every rule on, which must be green, then once per id they mark under RULE_OFF=<id>:ts, each test file in a
// process of its own with rule-env.ts loaded first. An id bites when some test goes red with it
// switched off. It names each id whose run stays green, and each whose marker no test reached.
//
//   node --experimental-strip-types client/test/bite.ts [id ...]
//
// It ends `ok bite: N of N ids go red` or `FAIL bite`. It is slow (a process per file per id),
// so gate 18 does not run it; a change that adds or moves a marker in its list does.
import { spawnSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const here = path.dirname(fileURLToPath(import.meta.url))
const env = path.resolve(here, '../src/rule-env.ts')
const file = (f: string): string => path.join(here, `${f}.test.ts`)
const FILES = ['open', 'write', 'answer', 'link', 'gaps', 'select', 'fold', 'lease', 'batch', 'room', 'setfn'].map(file)
/** Files an id's run adds to FILES: `subscribe.42`'s codec half is held by the codec's own tests (C2's and C3's). */
const OWN: Readonly<Record<string, readonly string[]>> = { 'subscribe.42': ['codec-log', 'codec-flow'].map(file) }
const filesOf = (id: string): readonly string[] => [...FILES, ...(OWN[id] ?? [])]

/**
 * The 56 ids C4's, C4b's, C5's and C7's files mark (2.12 pick 12, 2.13 pick 6, 2.14 pick 19, 2.19 pick 11),
 * `subscribe.42`, the codec's (C2, C3), `get.3` and `connect.9`, AV's (spec/SURFACE.md 5.5), the
 * batches' three (5.8), the rooms' `write-surface.5` (5.9), A8's eight (5.10), `.5` among
 * them, and slice 2's GC's two (spec/HEAL.md 4): 72 in all.
 */
export const IDS = [
  'lens.2', 'lens.3', 'write-surface.1', 'write-surface.2', 'write-surface.3', 'write-surface.13', 'links.3', 'error-shape.1', 'error-shape.3',
  'client-sessions.1', 'client-sessions.2', 'client-sessions.7', 'stream-numbers.1', 'stream-numbers.2', 'stream-numbers.3',
  'stream-numbers.6', 'stream-numbers.9', 'stream-numbers.14', 'methods.1', 'route-smart.1', 'route-smart.2',
  'open.1', 'open.2', 'open.6', 'world.1',
  // C5: select.ts, fold.ts, connect.ts, get.ts, positions.ts and client.ts.
  'selection.1', 'selection.2', 'selection.3', 'selection.4', 'selection.5', 'subscribe.10', 'subscribe.11', 'subscribe.13',
  'subscribe.14', 'subscribe.16', 'subscribe.18', 'subscribe.20', 'subscribe.27', 'subscribe.37', 'hold.1',
  'subscribe.15', 'subscribe.41', 'commit-object.1', 'commit-object.2', 'fold-all.1', 'fold-all.4', 'connect.3',
  'connect.2', 'link-ends.4', 'fault.1', 'get.1', 'get.2', 'positions.2', 'subscribe.25',
  // C7: lease.ts and client.ts.
  'presence-rows.1', 'client-sessions.5',
  // C2 and C3: the codec's must-understand record (record.ts), read by codec-log and codec-flow.
  'subscribe.42',
  // AV: get.ts and fold.ts.
  'get.3', 'connect.9',
  // A2's batches (spec/SURFACE.md 5.8): batch.ts and write.ts; and since the rooms' step
  // (5.9), `srchi-marks.15`'s room half in room.ts.
  'write-surface.6', 'srchi-marks.15', 'field-records.2',
  // The rooms' step (spec/SURFACE.md 5.9, write.ts's room half of `write-surface.5`) and A8 (5.10:
  // write.ts, batch.ts and setfn.ts).
  'write-surface.4', 'write-surface.5', 'write-surface.7', 'write-surface.8', 'write-surface.9',
  'write-surface.12', 'write-surface.14', 'write-surface.15',
  // Slice 2's GC: select.ts (spec/HEAL.md 4).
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
  const clean = [...new Set([...FILES, ...Object.values(OWN).flat()])].map((f) => run(f, null, path.join(tmp, 'clean'))).filter((x) => x !== null)
  if (clean.length > 0) {
    console.log(`FAIL bite: red with every rule on: ${clean.join(', ')}`)
    process.exit(1)
  }
  let bad = 0
  for (const id of ids) {
    const hit = path.join(tmp, `hit-${id}`)
    const red = filesOf(id).map((f) => run(f, id, hit)).filter((x) => x !== null)
    const reached = fs.existsSync(hit)
    if (red.length === 0 || !reached) bad++
    console.log(`  ${id.padEnd(20)} ${red.length > 0 ? `red: ${red.join(', ')}` : 'GREEN'}${reached ? '' : '; its marker was never reached'}`)
  }
  fs.rmSync(tmp, { recursive: true, force: true })
  if (bad > 0) {
    console.log(`FAIL bite: ${bad} of ${ids.length} ids do not bite`)
    process.exit(1)
  }
  console.log(`ok bite: ${ids.length} of ${ids.length} ids go red`)
}

if (process.argv[1] !== undefined && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main()
