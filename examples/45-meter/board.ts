// Shows this minute's units once a second, and each alert as it comes.
import { fero } from '../../server/index.ts'

const hosts = ['127.0.0.1:26451', '127.0.0.1:26452', '127.0.0.1:26453']
await fero.connect('market')
const usage: any = await fero('usage', { hosts })
const alerts: any = await fero('alerts', { hosts })

let sums: Record<string, number> = {}
usage.data.connect((rows: any) => { sums = rows })
alerts.data.connect((rows: any, change: any) => {
  for (const { type, key } of change.diff) {
    if (type !== 'remove') console.log(`ALERT ${key}: ${rows[key].units} units, the limit is ${rows[key].limit}`)
  }
})

setInterval(() => {
  const minute = new Date().toISOString().slice(0, 16)
  const now = Object.entries(sums).filter(([key]) => key.endsWith(minute))
  console.log(`${minute}: ${now.reduce((all, [, units]) => all + units, 0)} units from ${now.length} devices`)
}, 1000)
