// What must compile in a page (spec/TYPES.md): its `fero` is a client's open alone, typed by the
// server's handle, whose file it takes the type from and never loads. Never run.
import { fero } from '../client/src/web.ts'
import type { Bank } from './right.ts'

const bank = await fero<Bank>('bank', { project: 'shop' })
const paid: boolean = await bank.data.ada.pay(5)
bank.data.connect((rows) => console.log(rows.ada?.cents, paid))
