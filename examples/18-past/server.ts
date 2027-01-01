// The café's server. It keeps the menu.
import { fero } from '../../server/index.ts'

/** What a row holds. */
type Price = { price: number, by: string }

const menu = await fero.of<Price>()('menu', { server: true })

/** What a client needs to know: the rows. */
export type Menu = typeof menu
