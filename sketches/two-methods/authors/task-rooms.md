# The task

Write one TypeScript file that exports one constant, `rooms`: an object of methods,
`{ async name(arg, ctx) { ... } }`, for one resource. Types
may be loose (`any`). Node runs the file by stripping its types, so no `enum` and no parameter
properties. Read the guide first: it is all there is to know about the database.

**Many callers call these methods at the same moment, on the same rows, and other code of the app
writes to some of the same rows. A server may die at any point. The rules must hold all the same.**
A call that is refused changes nothing. Refuse with exactly the errors named here.

**rooms**: a row's key has two steps, the room and then a booking's id (it starts with `b`). A
booking's row is `{ from: number, to: number }`. A room may hold other rows too: `note`, which
other code writes, and any you need.
- `book({ room, id, from, to })`, called on the room: stores the booking, unless it overlaps one
  that is there: then `throw new Error('taken')`. One may start where another ends.
- `cancel({ room, id })`, called on the room: removes the booking.
- Rule: no two bookings of a room overlap, ever.

You may add methods and rows of your own. There is no database to try it on, so read your code
through once more against the rules when it is written.
