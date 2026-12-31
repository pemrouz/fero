// The page's server.
import { fero } from '../../server/index.ts'

const project = 'likes-page'
await fero('likes', { server: true, project })
await fero('here', { server: true, project })
