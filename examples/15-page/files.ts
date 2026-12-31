// Gives the browser the page and its code. In an app of yours, Vite or another bundler does this.
import fs from 'node:fs'
import http from 'node:http'
import { stripTypeScriptTypes } from 'node:module'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const HTML = `<!doctype html>
<meta charset="utf-8">
<title>15: a page</title>
<script type="importmap">{ "imports": { "data": "/data/api/index.js" } }</script>
<script type="module" src="/page.ts"></script>
<button>♥</button>
<p></p>
`

const repo = path.join(import.meta.dirname, '../..')
/** Where each folder the page loads from is on disk. */
const FOLDERS = {
  '/client/src/': path.join(repo, 'client/src'),
  '/data/': path.join(fileURLToPath(import.meta.resolve('data')), '../..'),
}

const server = http.createServer((ask, answer) => {
  const { pathname } = new URL(ask.url ?? '/', 'http://localhost')
  if (pathname === '/') return answer.setHeader('content-type', 'text/html').end(HTML)
  // On Node, `fero` is a server too. A page gets the part a browser can run.
  if (pathname === '/server/index.ts') return answer.writeHead(302, { location: '/client/src/web.ts' }).end()
  const [url, dir] = Object.entries(FOLDERS).find(([url]) => pathname.startsWith(url)) ?? []
  const file = pathname === '/page.ts' ? path.join(import.meta.dirname, 'page.ts') : path.join(dir ?? '', pathname.slice(url?.length))
  if (!/\.[jt]s$/.test(file) || !fs.existsSync(file)) return answer.writeHead(404).end()
  const code = fs.readFileSync(file, 'utf8')
  answer.setHeader('content-type', 'text/javascript').end(file.endsWith('.ts') ? stripTypeScriptTypes(code) : code)
})
server.listen(8015, '127.0.0.1', () => { console.log('open http://localhost:8015') })
