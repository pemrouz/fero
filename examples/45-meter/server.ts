// The meter's server. It adds the readings up and raises the alerts.
import { fero, op } from '../../server/index.ts'

// The most units a device may use in one minute. The same on every server.
const limits: Record<string, number> = { oven: 2000, heater: 6000 }

await fero.server()
const readings = await fero('readings', { server: true, rows: false })
const usage = await fero('usage', { server: true })
const alerts = await fero('alerts', { server: true })

// One row for each device and minute, such as `oven 2027-03-01T12:04`. It goes an hour after its last reading.
fero.derive(readings, usage, (reading: any) => {
  const minute = new Date(reading.value.at).toISOString().slice(0, 16)
  usage.set([`${reading.partition} ${minute}`], op.incr(reading.value.units), { from: reading, ttl: '1h' })
}, { name: 'usage' })

// Each new sum past the limit asks for the alert. The first one makes it, and the guard refuses the rest.
fero.derive(usage, alerts, (sum: any) => {
  const limit = limits[sum.partition.split(' ')[0]]
  if (limit === undefined || !(sum.value > limit)) return
  alerts.set([sum.partition], { units: sum.value, limit }, { from: sum, ttl: '1h', if: { absent: true } }).catch(() => {})
}, { name: 'alerts' })
