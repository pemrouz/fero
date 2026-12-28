// Someone in the shop: node visitor.ts <name>. It shows who is here, live.
import { fero } from '../../server/index.ts'

const name = process.argv[2] ?? 'ann'
await fero.connect('market')
const here: any = await fero('here', { hosts: ['127.0.0.1:26091'] })

here.data.connect((rows: any) => { console.log('here:', Object.keys(rows).sort().join(', ')) })
await here.data[name].set({ since: Date.now() }, { while: 'session' })
