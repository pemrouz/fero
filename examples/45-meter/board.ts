// Shows this minute's units once a second, and each alert as it comes.
import { fero, type Rows } from '../../server/index.ts'
import type { Alert } from './server.ts'

const usage = await fero<number>('usage')
const alerts = await fero<Alert>('alerts')

let sums: Rows<number> = {}
usage.data.connect((rows) => { sums = rows })
alerts.data.connect((_rows, change) => {
  for (const { key, row } of change.diff) {
    if (row) console.log(`ALERT ${key}: ${row.units} units, the limit is ${row.limit}`)
  }
})

setInterval(() => {
  const minute = new Date().toISOString().slice(0, 16)
  const now = Object.entries(sums).filter(([key]) => key.endsWith(minute))
  console.log(`${minute}: ${now.reduce((all, [, units = 0]) => all + units, 0)} units from ${now.length} devices`)
}, 1000)
