/** The price of an item, asked of another service, about 20 ms away. */
export const lookup = async (item: string): Promise<number> => { await new Promise((ok) => { setTimeout(ok, 20) }); return 100 + item.length }
