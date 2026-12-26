# Working on nit

[CONTRIBUTING.md](CONTRIBUTING.md) has the set-up, where things are, and what to run before a change is done (`mise check`, and `mise e2e` for the page).

## State and effects in `web/`

- **A flow with steps, waiting or failure** is an XState 6 machine: `web/shared/services/connection-service.ts` is the example. The machine says which state follows which. Nothing in its transitions talks to the server or reads the clock: that is the work it starts, or comes with the event.
- **One save, check or click that waits** needs no machine of its own: `useWork` and `useConfirm` (`web/ui/use-work.ts`) run the shared ones in `web/shared/lib/work.ts`.
- **The work a machine starts** that can fail in more than one way is an Effect, as in `web/modules/pull-request/review-post-service.ts`. Its type names every way it can fail, and it handles each one, so the machine gets an outcome and never a surprise.
- **An answer from nit's server** that a change rests on is checked with a Schema (`web/shared/server/answers.ts`), and its type comes from there.
- **A value the page shares** with no steps to it stays in the store, and one open or closed flag in one component stays `useState`.
- Components don't use Effect: they call a service and read the store.

## Files in `web/`

- A part of the page is a module, `web/modules/<name>/`: its state, services and logic at the top, and its components in `ui/`.
- A file is named in kebab-case (`review-service.ts`), and a component's as the component is (`Peek.tsx`). The lint checks it.
- Dates are read, said and compared in `web/shared/lib/date.ts`, with `@internationalized/date`; `Date.now()` is only a clock.
- Browser storage goes through `web/shared/lib/storage.ts` only (Biome bans `localStorage` and `sessionStorage` elsewhere). What lasts between visits is in IndexedDB through `idb-keyval`, read once a page by `keptQuery`, which the root route's loader (`web/router.tsx`) loads before the page draws: a component reads it with `useSuspenseQuery(keptQuery)`, and what is made outside React is handed the loaded `Kept`. What is one tab's alone is in `sessionStorage`. The query cache has its own store (`web/shared/server/query.ts`).
- What every module uses is in `web/shared/`: `state/` (the store), `server/` (calls and their types), `services/` (the page itself) and `lib/` (no nit in it). `web/ui/` has the pieces screens are drawn with, and `web/app/` the window that puts the modules together.
- Import another folder or module with `~/`, as in `~/shared/state/state`, and a file of the same one with `./` or `../`.
- Import from the file that has it: no index files, and no file that passes on another's exports.
- `scripts/layers.ts` runs with `mise lint` and says which folder may import which.
- A file holds one topic, not one function. Under about 50 lines it belongs in the file that uses it, its machine and its small components with it; past about 400, look for the second topic in it.
- What stays small is loaded on its own (`menubar.tsx`), read by a script (`ui/keys.ts`) or put in the place of a package (`modules/diff/no-shiki-langs.ts`).
- What the first page needs doesn't go into a file that imports a part of Base UI it doesn't: that part then loads with every page.
- Page tests run without a browser: `scripts/test-setup.ts` stands in for the window.

## Learning more about XState

nit uses XState 6, a beta that differs from 5 in most of its syntax. Before writing a machine, read `node_modules/xstate/docs/agents.md`, and `node_modules/xstate/docs/cheatsheet.md` for the syntax. `node_modules/xstate/docs/index.md` lists the rest.

## Learning more about Effect

This repository uses the Effect TypeScript library.

Before writing any Effect code, first read `node_modules/effect/AGENTS.md` **completely**, and follow the links in the file when required.

If you need to learn more about particular Effect APIs and concepts that the guide doesn't cover, search through the source code in `node_modules/effect/src`.
