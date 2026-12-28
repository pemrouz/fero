// Three wallets send to each other without a stop, while the server that leads their row dies and
// comes back, twice. The second time a majority needs the one that came back. What must hold:
//
// 1. The wallets hold 300 together, at every change that is seen.
// 2. No wallet is ever below zero, though many sends ask for more than there is.
// 3. A send its wallet was told of is in the history once, and no other send is.
// 4. A wallet has what it had at first, and what its history adds and takes.
// 5. One id moves the money once, also when it is asked for five times.
import { fero } from '../../server/index.ts'
import { check, same, type Terminal, until } from '../lib.ts'

const names = ['ann', 'ben', 'cat']

await check(import.meta, async (t) => {
  const servers = new Map<number, Terminal>()
  const start = async (n: number) => {
    const s = t.server(n)
    servers.set(n, s)
    await s.sees(new RegExp(`^server ${n} is up`), 30)
  }
  await Promise.all([1, 2, 3].map(start))
  const watch = t.start('watch')
  await watch.sees('300 in all: ann 100, ben 100, cat 100')

  // One send, asked for five times, as by a wallet that hears no answer.
  const link = await fero.connect('market')
  const bank: any = await fero('bank', { hosts: ['127.0.0.1:26421', '127.0.0.1:26422', '127.0.0.1:26423'] })
  const send = { id: crypto.randomUUID(), from: 'ann', to: 'ben', amount: 1, at: Date.now() }
  await Promise.all(Array.from({ length: 5 }, () => bank.data.all.send(send)))
  // Its id with another amount is another send: refused, and the history keeps the first.
  same('an id used twice', await bank.data.all.send({ ...send, amount: 2 }).catch((e: any) => e.code), 'conflict')
  link.close()

  const wallets = names.map((name) => ({ name, typed: 0, terminal: t.start('wallet', name) }))
  const answers = (w: Terminal) => w.lines.filter((l) => /^(sent|not sent)/.test(l))
  // Each wallet has ten sends waiting. They go round, and ask for 1 to 60.
  const typing = setInterval(() => {
    for (const [i, w] of wallets.entries()) {
      for (const until = answers(w.terminal).length + 10; w.typed < until; w.typed++) {
        w.terminal.type(`${names[(i + 1 + w.typed % 2) % 3]} ${w.typed * 7 % 60 + 1}`)
      }
    }
  }, 20)
  const more = (what: string) => {
    const at = wallets.map((w) => answers(w.terminal).length)
    return until(`100 more answers for each wallet ${what}`, () => wallets.every((w, i) => answers(w.terminal).length >= at[i]! + 100))
  }
  const again = () => wallets.flatMap((w) => w.terminal.lines).filter((l) => l === 'no answer, asking again').length
  await more('at first')

  for (const time of ['once', 'twice']) {
    // The row `all` is in the group bank/1.
    const n = await until('a leader of bank/1', () =>
      [...servers].find(([, s]) => s.lines.findLast((l) => l.includes(' leads '))?.includes('bank/1'))?.[0])
    const asked = again()
    await servers.get(n)?.crash()
    servers.delete(n)
    await until('a wallet asks again', () => again() > asked)
    await more(`after a leader died ${time}`)
    await start(n)
  }
  clearInterval(typing)
  await until('every send is answered', () => wallets.every((w) => answers(w.terminal).length === w.typed))

  const seen = watch.lines.map((l) => l.match(/-?\d+/g)!.map(Number))
  same('the changes with another sum than 300', seen.filter(([sum, ...has]) => sum !== 300 || has.reduce((a, b) => a + b) !== 300), [])
  same('the changes with a wallet below zero', seen.filter((all) => all.some((n) => n < 0)), [])

  for (const { name, terminal } of wallets) {
    const sent = answers(terminal).filter((l) => l.startsWith('sent')).map((l) => l.slice(5))
    same(`${name} had sends that were refused`, sent.length < answers(terminal).length, true)
    terminal.type('history')
    const now = Number(/(\d+) now$/.exec(await terminal.sees(/^history: 100 at first/))?.[1])
    const history = terminal.lines.filter((l) => /^history: [-+]/.test(l)).map((l) => l.slice(9))
    same(`what ${name} sent, by the history`, history.filter((l) => l.startsWith('-')).map((l) => l.slice(1)), name === 'ann' ? ['1 to ben', ...sent] : sent)
    same(`what ${name} has, by the history`, history.reduce((sum, l) => sum + Number.parseInt(l, 10), 100), now)
  }
  console.log(`${wallets.map((w) => w.typed).join(' + ')} sends, ${again()} asked again`)
})
