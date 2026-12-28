// The shop's server. It counts the visits to each page and keeps the counts, not the visits.
import { fero, op } from '../../server/index.ts'

await fero.server()
const visits = await fero('visits', { server: true, rows: false })
const pages = await fero('pages', { server: true })

fero.derive(visits, pages, (visit: any) => {
  pages.set([visit.value.page], op.incr(1), { from: visit })
}, { name: 'pages' })
