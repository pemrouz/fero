// The shop's server. It counts the visits to each page and keeps the counts, not the visits.
import fs from 'node:fs'
import { fero, op } from '../../server/index.ts'

const dir = `${import.meta.dirname}/data`
fs.mkdirSync(dir, { recursive: true })

const server = await fero.server({ project: 'market', hosts: ['127.0.0.1:26111'], me: 0, dir })
process.on('SIGINT', () => { server.stop(); process.exit(0) })

const visits = await fero('visits', { server: true, rows: false })
const pages = await fero('pages', { server: true })

fero.derive(visits, pages, (visit: any) => {
  pages.set([visit.value.page], op.incr(1), { from: visit })
}, { name: 'pages' })

console.log('shop is open')
