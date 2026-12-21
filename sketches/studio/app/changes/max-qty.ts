// Bramble: a bakery's click-and-collect orders, and the kitchen's tickets.

const PRICES: Record<string, number> = {
  'sourdough': 6.5, 'croissant': 3.3, 'cinnamon-bun': 3.9,
  'oat-flat-white': 3.8, 'baguette': 2.2, 'rye-loaf': 5.9,
}
const OPEN = '07:30'

export const methods = {
  // Checks the cart, adds up the total and writes the order.
  place: async (cart: any, { at }: any) => {
    const items = cart.items
    if (items.length === 0) throw new Error('Cart is empty')
    if (cart.pickup.slot < OPEN) throw new Error(`We open at ${OPEN}; pick a later slot`)
    const big = items.find((i: any) => i.qty > 20)
    if (big) throw new Error(`At most 20 of one item per order; ${big.qty} ${big.sku} asked`)
    const total = items.reduce((sum: number, i: any) => sum + i.qty * PRICES[i.sku], 0)
    at.set({ customer: cart.customer, items, total, pickup: cart.pickup, status: 'placed' })
    return { total }
  },

  // Marks the order paid and keeps the card's last digits.
  pay: async (payment: any, { at }: any) => {
    at.status = 'paid'
    at.payment = { card: payment.card, amount: payment.amount }
    return 'paid'
  },

  // Staff cancel an order, with a reason.
  cancel: async (why: any, { at }: any) => {
    at.status = 'cancelled'
    at.reason = why.reason
    return 'cancelled'
  },
}

// Turns each change of an order into the kitchen's ticket for it.
export const kitchen = (e: any, tickets: any) => {
  const order = e.partition
  if (e.rec.type === 'remove') return tickets.remove([order], { from: e })
  if (e.value !== undefined) {
    const lines = e.value.items.map((i: any) => `${i.qty} × ${i.sku}`)
    return tickets.set([order], { lines, status: 'waiting for payment' }, { from: e })
  }
  const field = e.rec.path?.[0]
  if (field === 'status' && e.rec.value === 'paid') return tickets.set([order, 'status'], 'to make', { from: e })
}
