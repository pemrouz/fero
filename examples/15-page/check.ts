// A browser is given every file the page needs, and the page counts a press and who is here.
import { check, same, until } from '../lib.ts'

/** Loads the page as a browser does, each file it imports, and says how many there are. */
const load = async (at: string): Promise<number> => {
  const html = await (await fetch(at)).text()
  const { imports } = JSON.parse(/"importmap">(.*?)</.exec(html)?.[1] ?? '{}')
  const seen = new Set<string>()
  const get = async (url: string): Promise<void> => {
    if (seen.has(url)) return
    seen.add(url)
    const file = await fetch(url)
    same(url, [file.status, file.headers.get('content-type')], [200, 'text/javascript'])
    const code = await file.text()
    for (const [, to = ''] of code.matchAll(/^(?:import|export)\b(?:[^'"]*?\bfrom)?\s*['"](.+?)['"]/gm)) {
      await get(new URL(imports[to] ?? to, file.url).href)
    }
  }
  await get(new URL(/src="(.+?)"/.exec(html)?.[1] ?? '', at).href)
  return seen.size
}

await check(import.meta, async (t) => {
  t.start('server')
  const files = t.start('files')
  const at = (await files.sees(/^open /)).slice('open '.length)
  await until('the whole page loads', async () => (await load(at)) > 50)

  // The page itself runs here, on what it uses of a document.
  const button = { textContent: '', onclick: (): void => {} }
  const p = { textContent: '' }
  Object.assign(globalThis, { document: { querySelector: (what: string) => (what === 'button' ? button : p) } })
  await import('./page.ts')
  await until('one is here', () => p.textContent === '1 here')
  button.onclick()
  button.onclick()
  await until('two presses', () => button.textContent === '♥ 2')
})
