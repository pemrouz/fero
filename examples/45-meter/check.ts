// What must hold, though the leader of a busy group dies in the middle and comes back:
// 1. Every reading answered is in the sum of its device and minute, once.
// 2. A sum holds nothing nobody sent: only a reading that failed as `unknown` may be there or not.
// 3. A device has an alert for a minute if and only if its sum there passed its limit. The board
//    says so once, and the alert names the first sum past the limit.
// 4. The readings go on within 10 seconds of the death, and the board's sum climbs with them.
// 5. The readings themselves are not kept as rows.
import { fero } from '../../server/index.ts'
import { check, same, type Terminal, until } from '../lib.ts'

const limits: Record<string, number> = { oven: 2000, heater: 6000 }
/** The most units in one reading. */
const most = 3

await check(import.meta, async (t) => {
  const servers = await t.servers(3)
  const board = t.start('board')
  const gateways = [t.start('devices'), t.start('devices')]
  const [readings, usage]: any[] = await Promise.all(['readings', 'usage'].map((name) => fero(name)))
  let sums: Record<string, number> = {}
  usage.data.connect((rows: any) => { sums = rows })
  const counted = () => Object.values(sums).reduce((all, n) => all + n, 0)

  /** Every gateway has 2,000 more answers, and what the servers counted climbs too. */
  const goesOn = async (what: string) => {
    const answered = (g: Terminal) => Number(/^answered (\d+)/.exec(g.lines.findLast((l) => l.startsWith('answered')) ?? '')?.[1] ?? 0)
    const before = gateways.map(answered), units = counted()
    await until(`2,000 more readings a gateway ${what}`, () => gateways.every((g, i) => answered(g) >= (before[i] ?? 0) + 2000) && counted() > units, 10)
  }
  await goesOn('at the start')
  const leader = await servers.leader('readings/0')
  await servers.kill(leader)
  await goesOn(`after server ${leader.server} died`)
  await servers.back(leader, 'readings')
  await goesOn(`after server ${leader.server} came back`)

  // How long the run took so far hangs on how soon the server came back, so the readings go on until
  // the oven has passed its limit in one minute.
  const over = () => Object.keys(sums).filter((key) => (sums[key] ?? 0) > (limits[key.split(' ')[0] ?? ''] ?? Infinity)).sort()
  await until('the oven passed its limit', () => over().some((key) => key.startsWith('oven ')), 30)

  for (const g of gateways) g.type('stop')
  const sent: Record<string, number> = {}
  let failed = 0
  for (const g of gateways) {
    for (const line of await g.ends()) {
      const [, key, units] = /^sent (.+): (\d+)$/.exec(line) ?? []
      if (key) sent[key] = (sent[key] ?? 0) + Number(units)
    }
    failed += Number(/failed (\d+)$/.exec(g.lines.at(-1) ?? '')?.[1])
  }
  const total = Object.values(sent).reduce((all, n) => all + n, 0)
  await until('every reading answered is counted', () => counted() >= total)
  if (failed === 0) same('the sums', { ...sums }, sent)
  same('the sums that miss an answered reading', Object.keys(sent).filter((key) => !((sums[key] ?? 0) >= (sent[key] ?? 0))), [])
  same('the sums hold no more than was sent', counted() <= total + failed * most, true)

  const past = over()
  const alerts = () => board.lines.flatMap((l) => {
    const [, key, units, limit] = /^ALERT (.+): (\d+) units, the limit is (\d+)$/.exec(l) ?? []
    return key ? [{ key, units: Number(units), limit: Number(limit) }] : []
  })
  await until('the board shows every alert', () => alerts().length >= past.length)
  same('the alerts', alerts().map((a) => a.key).sort(), past)
  same('the alerts that do not name the first sum past the limit', alerts().filter((a) =>
    a.limit !== limits[a.key.split(' ')[0] ?? ''] || a.units <= a.limit || a.units > a.limit + most), [])
  same('a reading, read back', await readings.data.oven.get().catch((e: { code: string }) => e.code), 'no-rows')
  await Promise.all([readings.close(), usage.close()])
})
