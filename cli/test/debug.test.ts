// `fero debug` over a run of real servers (cli/DESIGN.md 2.7). Its text is story.test.ts's.
import test from 'node:test'
import assert from 'node:assert/strict'
import type { List, Story } from '../../debug/words.ts'
import { spawn } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import type { Ran } from '../../debug/calls.ts'
import { until } from '../../server/test/real.ts'
import { ENTRY, FERO, project } from './project.ts'

const SERVER = `import { fero } from ${ENTRY}
await fero('orders', { server: true, methods: {
  fill: { at: 'row', async run(qty, ctx) { await ctx.at.set({ item: 'tea', qty }) } },
  sell: { at: 'row', async run(n, ctx) {
    const { qty } = await ctx.at.get()
    if (qty < n) throw new Error('only ' + qty + ' left')
    await ctx.at.qty.set(qty - n)
    return { left: qty - n }
  } },
  each: async (rows, ctx) => { for (const row of rows) await ctx.data[row].sell(1) },
} })
await fero('stock', { server: true })
`
/** A line without its time of day, which is the run's. */
const timeless = (out: string): string[] => out.split('\n').map((l) => l.replace(/ \d\d:\d\d:\d\d/, '').replace(/^ {2}\d+ ms +/, '  ').replace(/ {2,}/g, '  '))

test('a row\'s changes are read from the run\'s folder, while it is up and after it ended', { timeout: 60_000 }, async (t) => {
  const { fero, run, write } = await project(t)
  write('server.ts', SERVER)
  const none = await fero('debug', 'orders', 'o-1')
  assert.deepEqual([none.code, none.err], [2, 'fero: this folder has no run 1 yet\n      Start one with fero run, or name the folder of another.'])
  const up = run('--servers', '2')
  await fero('call', 'orders', 'o-1', 'fill', '2')
  await fero('call', 'orders', 'o-1', 'sell', '1')
  await fero('call', 'orders', 'o-1', 'sell', '5')
  await fero('set', 'stock', 'tea', '{"n":1}')

  const LIST = ['#1  fill(2)  done', '#2  sell(1)  done', '#3  sell(5)  refused: only 1 left'].map((l) => ` ${l}`)
  const list = await fero('debug', 'orders', 'o-1')
  assert.deepEqual([list.code, timeless(list.out), list.err], [0, LIST, ''], 'with nobody at the keyboard it lists, and ends')
  const row = await fero('debug', 'orders', 'o-1', '--do', 'row 2')
  assert.equal(row.out, 'orders o-1 right after #2\n{ "item": "tea", "qty": 1 }\nitem by #1, qty by #2\nbefore it: { "item": "tea", "qty": 2 }')
  const show = await fero('debug', 'orders', 'o-1', '--do', 'show #3')
  const told = timeless(show.out)
  assert.equal(told[0], '#3  sell(5) on orders o-1 at, refused: only 1 left')
  for (const l of [/a client asks$/, /try 1 is refused: only 1 left$/, /read o-1  \{ "item": "tea", "qty": 1 \}$/, /it is refused: only 1 left$/]) assert.ok(told.some((x) => l.test(x)), `${l} in\n${show.out}`)
  const all = await fero('debug', 'stock')
  assert.deepEqual(timeless(all.out), [' #1  tea  set { "n": 1 }  done'])

  // A program's answer is the library's, whole; an entry's own name stands for its number.
  const { entries } = JSON.parse((await fero('debug', 'orders', 'o-1', '--json', '--do', 'list refused')).out) as List
  assert.deepEqual(entries.map((e) => [e.row, e.call, e.reason]), [[['o-1'], { method: 'sell', arg: 5 }, 'only 1 left']])
  const { entry } = JSON.parse((await fero('debug', 'orders', 'o-1', '--json', '--do', `show ${entries[0]?.at}`)).out) as Story
  assert.deepEqual(entry, entries[0])

  up.child.kill('SIGINT')
  await up.code
  for (const words of [['orders', 'o-1'], ['shop/orders', 'o-1'], ['.fero/1', 'orders', 'o-1'], ['./.fero/1/', 'orders', 'o-1']]) assert.deepEqual(timeless((await fero('debug', ...words)).out), LIST, 'the run has ended')

  const says = async (words: string[], ...err: string[]): Promise<void> => {
    const r = await fero('debug', ...words)
    assert.deepEqual([r.code, r.out, r.err], [2, '', `fero: ${err.join('\n      ')}`])
  }
  await says(['order'], 'this run has no order', 'It has orders, stock.')
  await says(['orders', '--as', 'try'], 'this folder has no run try yet', 'Start one with fero run, or name the folder of another.')
  await says(['.fero/1', 'orders', '--as', 'try'], '--as picks a run by its name', '.fero/1 is one already: leave --as out.')
  await says(['cafe/orders'], 'this run has no cafe/orders', 'It has orders, stock.')
  await says(['.fero/9', 'orders'], '.fero/9 is not the folder of a run', 'Name one such as .fero/1.')
  await says(['.fero/1'], 'which resource?', 'Name it after the folder: fero debug .fero/1 orders.')
  await says(['orders', 'o-1', '--do', 'show 9'], 'there is no 9', 'See their numbers with list.')
  await says(['orders', 'o-1', '--do', 'shwo 3'], 'fero debug has no word shwo', 'Did you mean show?')
  await says(['orders', 'o-1', '--do', 'show x/y'], 'there is no entry x/y in these folders', 'See what there is with list, and what came of one with show.')
  await says(['orders', 'o-1', '--do', 'show 3 --json'], 'show <number> has no flag --json', 'See help. Put -- before a word that starts with a dash.')
  await says(['orders', 'o-1', '--do', 'show'], 'show needs more words', 'Type show <number>')
})

test('a call is run again with the code as it is now, and a watch tells each entry once it has ended', { timeout: 60_000 }, async (t) => {
  const { fero, run, write, start } = await project(t)
  for (const file of ['server.ts', 'app.ts']) write(file, SERVER)
  const up = run('app.ts')
  await fero('call', 'orders', 'o-1', 'fill', '2')
  await fero('call', 'orders', 'o-1', 'sell', '5')
  const again = async (...words: string[]): Promise<(string | number | null)[]> => {
    const { code, out, err } = await fero('debug', 'orders', 'o-1', '--do', ...words)
    return [code, out, err]
  }
  const SAFE = 'No row was changed, and nothing outside was reached.'
  assert.deepEqual(await again('run 2'), [0, `#2  sell(5) on orders o-1, again with app.ts: the same\n${SAFE}`, ''], 'the file of the run that is up')
  write('mended.ts', SERVER.replace('qty < n', 'qty < n && n < 5'))
  const MENDED = `#2  sell(5) on orders o-1, again with mended.ts: not the same
  then  refused: only 2 left
  now   set qty -3
        done, returned { "left": -3 }
${SAFE}`
  assert.deepEqual(await again('run 2 --with ./mended.ts'), [0, MENDED, ''])
  const ran = JSON.parse((await fero('debug', 'orders', 'o-1', '--json', '--do', 'run 2 --with mended.ts')).out) as Ran
  assert.deepEqual([ran.same, ran.then.reason, ran.now?.returned], [false, 'only 2 left', { left: -3 }])
  assert.equal((await fero('get', 'orders', 'o-1', '--json')).out, '{"item":"tea","qty":2}')

  // One line for each thing asked: a value that is JSON is not tried as a method's name first.
  const watch = start([FERO, 'debug', 'orders', '--do', 'watch done'])
  await until('it watches', () => watch.err.includes('watching orders; Ctrl-C stops it'))
  await fero('call', 'orders', 'each', '["o-1"]')
  await fero('call', 'orders', 'o-1', 'sell', '7')
  await fero('call', 'orders', 'o-1', 'fill', '9')
  await until('the last', () => watch.out.some((l) => l.includes('fill(9)')))
  watch.child.kill('SIGINT')
  assert.deepEqual([await watch.code, timeless(watch.out.join('\n'))], [0, [' #3  each(["o-1"])  done', ' #4  o-1  sell(1), by #3  done', ' #5  o-1  fill(9)  done']])

  up.child.kill('SIGINT')
  await up.code
  assert.match((await again('run 2'))[1] as string, /again with server\.ts: the same\n/, 'the main file of package.json, once the run has ended')
  write('stock.ts', SERVER.replaceAll("'orders'", "'shop'"))
  write('broken.ts', 'throw new Error(\'no \\x1b[31mred\\nhere\')\n')
  const NEEDS = '\n      Name the file your server starts from, as in run 3 --with server.ts.'
  assert.deepEqual(await again('run 2 --with stock.ts'), [1, '', `fero: stock.ts opens no server of orders; it opened shop, stock${NEEDS}`])
  assert.deepEqual(await again('run 2 --with broken.ts'), [1, '', 'fero: broken.ts threw before it opened orders: no  [31mred here, at broken.ts:1:7\n      Mend it, or name another file with --with.'])
  assert.deepEqual(await again('run 2 --with none.ts'), [2, '', `fero: there is no file none.ts${NEEDS}`])
})

test('a call is saved in a file, which runs again where there is no run', { timeout: 60_000 }, async (t) => {
  const { fero, run, write, dir } = await project(t)
  write('server.ts', SERVER)
  const up = run()
  await fero('call', 'orders', 'o-1', 'fill', '2')
  await fero('call', 'orders', 'o-1', 'sell', '5')
  up.child.kill('SIGINT')
  await up.code
  const save = async (words: string): Promise<(string | number | null)[]> => {
    const { code, out, err } = await fero('debug', 'orders', 'o-1', '--do', `save ${words}`)
    return [code, out.replace(/, \d+ bytes/, ''), err]
  }
  const KEPT = `sell-o-1.case: this one call, with these values in it:
  row    "o-1"
  arg    5
  item   "tea"
  qty    2
  threw  "only 2 left"
Run it anywhere: fero debug sell-o-1.case --with server.ts`
  assert.deepEqual(await save('2'), [0, KEPT, ''])
  const [, hides] = await save('2 --hide item')
  assert.match(hides as string, /^sell-o-1-2\.case: .*\n {2}item +"xxx"\n.*With item hidden it still does the same\.\n/s, 'and no file is written over')
  assert.match((await save('2 --hide qty,arg'))[1] as string, /With qty and arg hidden it does something else, so the value matters to what it did\./)
  assert.match((await save('2 --hide row'))[1] as string, /^sell-x-0\.case: .*\n {2}row +"x-0"\n/, 'nor is a hidden name in the file\'s')
  assert.match((await save('2 --hide tea'))[2] as string, /^fero: the call holds no tea: .*\n {6}See the names it holds with save 2\.$/)
  const { file, values, same } = JSON.parse((await fero('debug', 'orders', 'o-1', '--json', '--do', 'save 1')).out) as { file: string, values: object, same: boolean }
  assert.deepEqual([file, values, same], ['fill-o-1.case', { row: ['o-1'], arg: [2], item: ['tea'], qty: [2] }, true])

  // All there is beside the file is the code.
  fs.rmSync(path.join(dir, '.fero'), { recursive: true })
  write('mended.ts', SERVER.replace('qty < n', 'qty < n && n < 5'))
  const said = async (...words: string[]): Promise<(string | number | null)[]> => { const r = await fero('debug', 'sell-o-1.case', ...words); return [r.code, r.out, r.err] }
  assert.deepEqual(timeless((await said())[1] as string), [' #1  o-1  sell(5)  refused: only 2 left'])
  assert.match((await said('--with', 'mended.ts'))[1] as string, /^#1 {2}sell\(5\) on orders o-1, again with mended\.ts: not the same\n {2}then {2}refused: only 2 left\n {2}now {3}set qty -3\n/)
  assert.match((await said('--do', 'run 1'))[1] as string, /again with server\.ts: the same\n/)
  assert.deepEqual(await said('--do', 'row 1'), [2, '', 'fero: #1 is one call, and holds no history of a row\n      See what there is with list, and what came of one with show.'])
  assert.deepEqual(await said('o-1'), [2, '', 'fero: sell-o-1.case is one call, and has no "o-1"\n      Type fero debug sell-o-1.case'])
  assert.deepEqual(await said('--as', 'try'), [2, '', 'fero: --as picks a run\n      sell-o-1.case is one call: leave --as out.'])
  assert.deepEqual((await said('--with', 'mended.ts', '--do', 'show 1'))[0], 2)
  assert.deepEqual((await fero('debug', 'none.case')).err, 'fero: there is no file none.case\n      Name a call that save kept.')
  write('bad.case', '{}')
  assert.deepEqual((await fero('debug', 'bad.case')).err, 'fero: bad.case: not a saved call: it does not say it is one\n      Name a file that save wrote.')
  assert.deepEqual((await fero('debug', 'orders', 'o-1', '--with', 'mended.ts')).code, 2)
})

/** A process that takes its pipes for a terminal. */
const TERMINAL = 'data:text/javascript,process.stdin.isTTY=process.stdout.isTTY=true'

test('at a keyboard it takes words until Ctrl-D, and goes on after a wrong one', { timeout: 60_000 }, async (t) => {
  const { fero, run, write, dir, env } = await project(t)
  write('server.ts', SERVER)
  const up = run('--as', 'try')
  await fero('call', 'orders', 'o-1', 'fill', '2', '--as', 'try')
  const child = spawn(process.execPath, ['--import', TERMINAL, FERO, 'debug', 'orders', 'o-1'], { cwd: dir, env, stdio: 'pipe' })
  let out = ''
  for (const s of [child.stdout, child.stderr]) s.setEncoding('utf8').on('data', (d: string) => { out += d })
  const ended = new Promise((resolve) => { child.once('close', resolve) })
  t.after(() => { child.kill('SIGKILL') })
  const says = async (words: string, from = 0): Promise<void> => {
    for (const late = Date.now() + 10_000; !out.slice(from).includes(words);) {
      if (Date.now() > late) assert.fail(`no ${words} after ${JSON.stringify(out.slice(from))}`)
      await new Promise((resolve) => { setTimeout(resolve, 20) })
    }
  }
  /** Types a line, and waits for what it says. */
  const type = async (line: string, words: string): Promise<void> => {
    const from = out.length
    child.stdin.write(`${line}\r`)
    await says(words, from)
  }
  await says('> ')
  await type('shwo 1', 'Did you mean show?')
  await type('show 7', 'there is no 7')
  await type('row 1', 'before it: no row')
  await fero('call', 'orders', 'o-1', 'sell', '5', '--as', 'try')
  // Why it was refused is in the recording, which reaches the disk a moment behind the answer.
  while (!(await fero('debug', 'orders', 'o-1')).out.includes('only 2 left')) { /* again */ }
  await type('list "only 2"', '#2')
  await type('list', '#2')
  await type('show 2', 'it is refused: only 2 left')
  await type('help', 'Ctrl-D ends it.')
  await type('watch', 'watching orders o-1; enter stops it')
  const watched = out.length
  await fero('call', 'orders', 'o-1', 'sell', '6', '--as', 'try')
  await says('#3', watched)
  await type('', '> ')
  await type('show 3', '#3  sell(6)')
  await type('watch', 'enter stops it')
  await type('row 1', 'before it: no row')
  await type('run 1 --with="none of it.ts"', 'there is no file none of it.ts')
  await type('watch', 'enter stops it')
  child.stdin.end('\x04')
  assert.equal(await ended, 0, out)
  assert.ok(out.endsWith('\n'), 'and the shell has a line of its own')

  // The one run there was is read, whatever its name.
  up.child.kill('SIGINT')
  await up.code
  assert.deepEqual(timeless((await fero('debug', 'orders', 'o-1')).out), [' #1  fill(2)  done', ' #2  sell(5)  refused: only 2 left', ' #3  sell(6)  refused: only 2 left'])
})
