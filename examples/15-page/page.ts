// The page: a like button, and how many have it open, live in every tab.
import { fero, op } from '../../server/index.ts'

// The same name as in server.ts. On Node a client has it from its folder, and a page has none.
const project = 'likes-page'
const likes = await fero<number>('likes', { project })
const here = await fero('here', { project })

const button = document.querySelector('button')!
const count = document.querySelector('p')!

likes.data.post.connect((n) => { button.textContent = `♥ ${n ?? 0}` })
button.onclick = () => { likes.data.post.set(op.incr(1)) }

here.data.connect((tabs) => { count.textContent = `${Object.keys(tabs).length} here` })
await here.data[crypto.randomUUID()].set({ since: Date.now() }, { while: 'session' })
