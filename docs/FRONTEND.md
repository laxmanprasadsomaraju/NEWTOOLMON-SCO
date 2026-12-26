# Web app guide
`apps/web`: Next.js App Router. `(app)` is the product, `(payload)` the content admin at `/admin`. Pages under `(app)/(main)` get the shell.

- **Data**: `lib/data.ts` hooks only (`useList`, `useRow`, `useSave`, `useAction`, `useMe`, `useCan`). Query keys start with the resource key; board data uses `['board', boardId, …]`, items `['item', id]`, so `lib/realtime.ts` can refresh them.
- **Components**: compose `components/ui`, `components/records` (schema-driven table, form, pickers), `components/icon`, `components/charts`. Don't restyle natives in feature code.
- **Tokens** live in `globals.css`. No raw greys; hex only for user-chosen label colours through `Pill`/`.pill`. Every screen works in light and dark, from 380 px up, by keyboard.
- **Density**: this is an all-day tool. 13–14 px text, 30–36 px rows, tabular numerals, tables over cards. One primary button per view. No gradients, no decorative icons, no card-in-card, no shadows except on floating layers.
- **States**: every query has loading (skeleton shaped like the content), empty (says what goes here and offers the action) and error with retry. Mutations are optimistic where the user is typing or dragging, and roll back on error.
- **Copy**: sentence case, plain verbs, the button names the outcome ("Send quote"). Errors say what to do next.
- **Permissions**: hide what `useCan` denies; the server still enforces.

## Tabs and pages side by side
Pages open as tabs, and up to two more beside the first. A side page is the real page, so write every page as if two copies could be open:
- Read and change the address with `usePlace()` from `lib/panes` or with Next's hooks, never through `location` or `history`.
- Shortcuts on `window` first ask `inFront(place)`: only the pane in use answers.
- Breakpoints (`sm:` to `2xl:`, `max-sm:`) measure the pane, not the window.
- Add a new page to `components/shell/routes.tsx`; a test fails if it is missing.
- `Drawer` docks beside the page when there is room and covers it when there isn't. Drag previews go in `Lifted`.
- `useOpen()` gives `tab(href)` and `beside(href, name)` for menus.

## Identifiers
The drawing surface on a canvas is a third-party component: its own toolbar has no ids of ours. Everything around it does.

Everything a person or an agent can click or fill in has a permanent id, so automation never depends on wording, language or layout.
- `data-action="reports.builder.save-report"`: the control. Written into the source once and never derived again; don't rename one.
- `data-item="<id>"` on the row, card or list entry around it: which of many. `[data-item="<uuid>"] [data-action="records.edit"]` is one button.
- `data-value` says which option, tab or column a repeated control stands for; a link is told apart by its `href`.
- `data-region`: an open dialog or panel. Its buttons are `<id>.confirm`, `.cancel` and `.close`.
- `data-region` also names the parts every page has: `shell.sidebar`, `shell.top-bar`, `page`, `page.header`, `page.toolbar`, `page.content`. Page, region, item and action together place any control, for tours, analytics or a product map. Help on any page → **Show element names** points them out, copies selectors and downloads the page's list as JSON.
- A choice's list is `<id>.search`, `<id>.option` with `data-value`, `<id>.create` and `<id>.clear`. Tabs are `<id>.<tab>`. Navigation is `nav.<page>`.
- `data-field` on a form field, and `data-page` on `<body>`: the page's pattern, such as `/projects/[id]`.

New controls get theirs with `node tools/ui-ids.mjs write`, which also updates the map (`crates/server/src/ui-map.json`). CI runs `check`: no control without an id, no id twice. In a menu entry the id is `act`. Agents search the map with the MCP tool `find_control` or `GET /ui-map`.

The map also says what each control does. `tools/ui-calls.mjs` follows its handler through the code to the API calls it makes (`calls`), what appears (`opens`), where it leads (`goes`), the choices written in the code (`options`) and, for a field, the button that saves it (`saved_by`). `screen_only` means it was followed to its end without a call. When the code can't be followed, `check` fails: call `api.…` with an address that can be read, or say what it does in `tools/ui-reasons.json`, either in words or as `{"calls":[…]}`. Every call has to be in `docs/API.md`; a test compares them.

`e2e/ids.cjs` also fails when a control or a dialog has no name that is read out.
