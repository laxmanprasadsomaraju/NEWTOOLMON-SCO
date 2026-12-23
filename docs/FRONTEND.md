# Web app guide
`apps/web`: Next.js App Router. `(app)` is the product, `(payload)` the content admin at `/admin`. Pages under `(app)/(main)` get the shell.

- **Data**: `lib/data.ts` hooks only (`useList`, `useRow`, `useSave`, `useAction`, `useMe`, `useCan`). Query keys start with the resource key; board data uses `['board', boardId, …]`, items `['item', id]`, so `lib/realtime.ts` can refresh them.
- **Components**: compose `components/ui`, `components/records` (schema-driven table, form, pickers), `components/icon`, `components/charts`. Don't restyle natives in feature code.
- **Tokens** live in `globals.css`. No raw greys; hex only for user-chosen label colours through `Pill`/`.pill`. Every screen works in light and dark, from 380 px up, by keyboard.
- **Density**: this is an all-day tool. 13–14 px text, 30–36 px rows, tabular numerals, tables over cards. One primary button per view. No gradients, no decorative icons, no card-in-card, no shadows except on floating layers.
- **States**: every query has loading (skeleton shaped like the content), empty (says what goes here and offers the action) and error with retry. Mutations are optimistic where the user is typing or dragging, and roll back on error.
- **Copy**: sentence case, plain verbs, the button names the outcome ("Send quote"). Errors say what to do next.
- **Permissions**: hide what `useCan` denies; the server still enforces.
