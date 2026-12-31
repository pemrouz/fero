# 15: a web page

A page in a browser opens a resource and reads and writes it live, with the same calls as a program
on Node.

```sh
node server.ts          # terminal 1
node files.ts           # terminal 2: gives the browser the page
```

Open http://localhost:8015 in two tabs, side by side. Press the heart in one, and both count. Close
one, and the other says `1 here`.

## What to look at

- `page.ts` is all of the page's code. `fero`, `connect`, `set` and `op.incr` are what 02 and 05 use.
- **The project has a name here**, the same in `server.ts` and `page.ts`. A program on Node takes it
  from its folder. A page has no folder, so it says which project it means.
- **No address is written down.** The page asks the address book on this computer, as a program does.
- `{ while: 'session' }` ties a row to the page, as in 09. When the tab closes, the row goes at once.
- `files.ts` is here so that the example needs nothing installed. In your app, Vite or another
  bundler gives the browser your code, and `import { fero } from 'fero'` is all it needs.
- For now a page must be served from this computer: `localhost` or `127.0.0.1`, any port. A page of
  another site is refused, so no site you visit can read your rows.
