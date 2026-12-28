// One of the bank's three servers: node server.ts <1|2|3>.
import fs from 'node:fs'
import { fero, FeroError, op } from '../../server/index.ts'

const n = Number(process.argv[2])
const hosts = ['127.0.0.1:26421', '127.0.0.1:26422', '127.0.0.1:26423']
const dir = `${import.meta.dirname}/data/${n}`
fs.mkdirSync(dir, { recursive: true })

const server = await fero.server({ project: 'market', hosts, me: n - 1, dir })
process.on('SIGINT', () => { server.stop(); process.exit(0) })

const bank = await fero('bank', {
  server: true,
  methods: {
    // The same `id` moves the money once, however often it is called.
    async send({ id, from, to, amount, at }: any, ctx: any) {
      if (!Number.isSafeInteger(amount) || amount < 1) throw new Error('send a whole number, 1 or more')
      if (from === to) throw new Error('send it to someone else')
      const send = { from, to, amount, at }
      try {
        await ctx.batch([
          { key: ['all', 'sends', id], value: send, if: { absent: true } },
          { key: ['all', 'money', from], value: op.incr(-amount, { min: 0 }) },
          { key: ['all', 'money', to], value: op.incr(amount), if: { present: true } },
        ])
      } catch (e) {
        if (!(e instanceof FeroError) || e.code !== 'conflict') throw e
        // Which one said no? If this very send is there, an earlier try did it. If not, this is a conflict too.
        await ctx.at.sends[id].set(send, { if: { equals: send } })
      }
    },
  },
})

// The first server to come here opens the wallets.
await bank.set(['all'], { money: { ann: 100, ben: 100, cat: 100 }, sends: {} }, { if: { absent: true } })
  .catch((e: any) => { if (e.code !== 'conflict') throw e })
console.log(`server ${n} is up, pid ${process.pid}`)

// Say what this one leads.
let said = ''
setInterval(() => {
  const mine = server.health().groups.filter((g) => g.role === 'leads' && g.name === 'bank')
  const line = `server ${n} leads ${mine.map((g) => `${g.name}/${g.group}`).join(', ') || 'nothing'}`
  if (line !== said) console.log(said = line)
}, 100)
