// What must hold, whatever dies:
//   1. Every job added ends: done, or failed after three tries. None is lost.
//   2. A job ends once. Nothing is written over its end.
//   3. Each try of a job is one worker's alone, and only the worker of the last try has done it.
//   4. A worker that was paused past the deadline is too late: the other worker's result stays.
// Three clients add jobs at once, for four workers. One worker is paused, one killed, and the
// server that leads `jobs/0` is killed in the middle and started again.
import { fero } from '../../server/index.ts'
import { check, same, type Terminal, until } from '../lib.ts'

let link: Awaited<ReturnType<typeof fero.connect>> | undefined
await check(import.meta, async (t) => {
  const servers = new Map<number, Terminal>()
  for (const n of [1, 2, 3]) servers.set(n, t.server(n))
  for (const [n, s] of servers) await s.sees(new RegExp(`^server ${n} is up`))

  // The check watches too, and notes each version in which a job is at its end.
  link = await fero.connect('market')
  const jobs: any = await fero('jobs', { hosts: ['127.0.0.1:26441', '127.0.0.1:26442', '127.0.0.1:26443'] })
  let rows: any = {}
  const ends = new Map<string, Set<string>>()
  jobs.data.connect((now: any, c: any) => {
    rows = now
    for (const { key, version } of c.diff) {
      if (now[key]?.state === 'done' || now[key]?.state === 'failed') ends.set(key, (ends.get(key) ?? new Set()).add(version))
    }
  })

  const workers = ['w1', 'w2', 'w3', 'w4'].map((name) => t.start('worker', name))
  const [w1, w2] = workers as [Terminal, Terminal]
  const pid = Number((await w1.sees(/^w1 is up/)).split(' ').at(-1))
  for (const w of workers.slice(1)) await w.sees(/ is up/)
  const towns = (from: string) => Array.from({ length: 6 }, (_, i) => `${from} ${i}`)
  const adding = [t.start('add', ...towns('Pune')), t.start('add', ...towns('Lima'), ''), t.start('add', ...towns('Cairo'))]

  /** Waits for the worker to take a job, and gives the job's id. */
  const takes = async (w: Terminal) => (await w.sees(/ takes /)).split(/[ ,]/)[2] as string
  const slow = await takes(w1)
  process.kill(pid, 'SIGSTOP')
  const orphan = await takes(w2)
  await w2.crash()

  const leader = await until('a leader of jobs/0', () =>
    [...servers].find(([, s]) => s.lines.findLast((l) => l.includes(' leads '))?.includes('jobs/0'))?.[0])
  const before = ends.size
  await servers.get(leader)?.crash()
  await until('five more jobs end with a server dead', () => ends.size >= before + 5)
  servers.set(leader, t.server(leader))

  // The paused worker's job may be the one with no address, which ends failed.
  await until('other workers have ended the job of the paused one', () => ends.has(slow))
  // Within 10 s of the pause: after that fero itself refuses the late write, with `lapsed`.
  process.kill(pid, 'SIGCONT')
  await w1.sees(`w1 is too late for ${slow}: conflict`)
  for (const a of adding) await a.ends()

  // The paused worker and the server that died both go on.
  await servers.get(leader)?.sees(/ is up/)
  await t.run('add', ...towns('Quito'))
  await w1.sees(/ has done /)

  const said = workers.flatMap((w) => w.lines)
  same('the jobs kept', Object.keys(rows).length, 25)
  same('the jobs that ended more than once', [...ends].filter(([, versions]) => versions.size !== 1).map(([id]) => id), [])
  for (const [id, job] of Object.entries<any>(rows)) {
    if (job.address === '') same(`${id}, with no address,`, [job.state, job.tries], ['failed', 3])
    else same(`${id}'s end`, [job.state, job.label], ['done', `TO ${job.address.toUpperCase()}`])
    same(`the workers that have done ${id}`, said.filter((l) => l.endsWith(` has done ${id}`)), job.state === 'done' ? [`${job.worker} has done ${id}`] : [])
    same(`the tries of ${id}`, said.filter((l) => l.includes(` takes ${id},`)).map((l) => l.split(' ').at(-1)).sort(),
      Array.from({ length: job.tries }, (_, i) => String(i + 1)))
  }
  same('the tries of the paused and the killed worker\'s jobs', [rows[slow].tries > 1, rows[orphan].tries > 1], [true, true])
})
// Not before the end: closing the link empties `rows`.
link?.close()
