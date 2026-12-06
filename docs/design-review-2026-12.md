# Design review, December 2026

Status: **review done, clear fixes in progress** (2026-12-04, on 0.44.0).

A pass over every screen before the soft launch, looking for what makes DbRover look
unfinished rather than for missing features: screens of a kind laid out differently, controls
out of line, cramped or truncated text, weak hierarchy, unclear wording. Each finding says where
it is, what is wrong, what would fix it, and whether the fix is **clear** (one obvious right
answer, done here or listed as a follow-up) or a **judgement call** (a redesign, a new colour, a
matter of taste: left for the owner).

## How the screens were seen

Every scene the manual's screenshots come from, plus the screens the manual has no picture of
(the other settings pages, the menus, the data source menu, deleting a data source, About), were
rendered with egui_kittest in the light and the dark theme, each in the manual's window and in a
narrow one of 860 × 640 points, about half a laptop screen. That is 414 pictures. The test that
renders them is `design_review_screenshots` in `crates/dbrover-app/src/screenshots/review.rs`:

```text
cargo test -p dbrover-app --bin dbrover design_review_screenshots -- --ignored
```

It writes to `target/design-review` and takes `DBROVER_SCREENSHOTS_ONLY` like the manual's
scenes. Pictures are kept out of the repository; the ones a finding points at went to the
coordinating session's notes.

## Findings, by how much they get in the way

### 1. The MCP settings page is laid out unlike every other page — clear, fixed

Settings › MCP put its defaults in one oversized card of its own: a checkbox grid whose zebra
rows stopped short of the card's edge, row limit and timeout as plain number fields, and its own
**Save MCP defaults** and **Discard** buttons under them, while every other page saves a change
as it is made. A project's page (Settings › *project*) did the same with **Save project
settings**, **Discard** and a dot in the page list until saved.

Fix: each permission, the row limit, the statement timeout and the schemas are now ordinary
settings rows (title, description, control on the right) in two sections, *What MCP clients may
do* and *Limits*, with the same toggles and menus as the other pages, and they save as soon as
they change. A project's page uses the same rows; each overridden one has a **Reset** link where
the default would say *Default*. The rows are settings of their own in the page search, so
"timeout" finds the statement timeout rather than the whole MCP block. The schema list commits
when the field loses focus or Only is picked, so a half-typed list isn't saved.

### 2. A settings page runs off the tab in a narrow window — clear, fixed

The page set its width with `set_max_width(PAGE_MAX_WIDTH)`, which in egui sets the width
rather than capping it, so in a window narrower than the page the cards ran past the tab's edge
and every control on the right (toggles, menus, segmented choices) was cut off. Fixed by capping
at the width the tab has; a test opens Settings in an 860-point window and checks the Theme
control is inside it.

### 3. The settings footer names the wrong file — clear, fixed

"Saved in …/settings.toml" with a Reload link closed every page, including MCP, whose defaults
go to `projects.toml`, and Files and Appearance, whose settings aren't in `settings.toml` at
all. Each setting now knows where it is saved; the footer names `settings.toml` (with Reload)
only on pages that have such a setting, and `projects.toml` on MCP and project pages.

### 4. A dialog taller than the window has its buttons off screen — clear, fixed

Modal dialogs grow with what they hold and egui doesn't stop them at the window's edge. In the
narrow window, Export rows is taller than the window: its title is under the menu bar and
**Export…** is below the bottom edge, so it can't be clicked. The CSV import and the data source
dialogs come close. Fix: a modal is at most as tall as the window and scrolls what it holds,
footer included. Keeping the footer in view while the rest scrolls would be better still, but
needs each dialog to hand its footer over separately: a follow-up.

### 5. Form rows are zebra-striped, and the stripes stop short — clear, fixed

The theme turns on `visuals.striped` for the whole app, so every `egui::Grid` is striped, forms
included: the data source dialog's fields, the new user, role, schema, index and view dialogs,
statement parameters, the session facts in Server activity. A stripe is as wide as the grid's
widest row rather than the card, so it ends partway across, and stripes on a two-field form read
as a table. Fix: grids are plain unless they are a table of rows (the results grid, the plan,
report runs and steps, a table's columns and keys), which ask for stripes themselves.

### 6. Unticked checkboxes look like radio buttons — clear, fixed

egui draws a checkbox's box with the widgets' corner radius, which the theme sets to 6 points
for buttons and fields; on a 14-point box that is nearly a circle. An unticked checkbox (Export
data sources, Server activity's Idle and Background, a table's Nullable column, DDL parts, the
data source dialog's Read-only and SSH) is a grey circle, the same as an unpicked radio button.
Fix: checkboxes get a small radius of their own, so they stay square.

### 7. A section caption repeats its only row — clear, fixed

Settings › Appearance has a *Theme* section whose one row is *Theme*; Settings › Files has a
*Settings folder* section whose one row is *Settings folder*. The caption adds nothing and makes
the page look like a stutter. Fix: the captions say what the section is about instead (*Colours*,
*Location*).

### 8. The settings page list is cut off with no sign there is more — judgement call

In the manual's window the page list ends partway through *Files*; Keymap, Custom actions and
Exports are below the edge and only a scroll shows them, and when one of them is open its
highlighted entry can't be seen. Options: scroll the list to the open page, or make the list
denser (it has 30 % more spacing than the explorer). Left for the owner, since density is a
look decision.

### 9. Two dialog styles side by side — judgement call

The object dialogs (new table, modify table, new view, new user, drop) are floating windows
with egui's title bar, centred and grey; every modal (dump, restore, export, import, data source,
password) has the badge header: icon, title left, subtitle. D8 kept egui's title bar for floating
windows on purpose (it is how they are moved), but side by side the two look like two apps.
Options: make the object dialogs modals with the badge header, or give windows a title bar in
the badge style. A redesign, so left.

### 10. Menu bar menus have no icons, context menus do — judgement call

File, View, Code and Help list plain text, while the explorer's and the grid's context menus put
a Phosphor icon on every item. Both are common; mixing them is the odd part. Either add icons to
the menu bar (macOS's own menus mostly don't) or drop them from context menus.

### 11. Welcome tab — judgement calls

- The motto reads "Browse and Query databases", with a capital Q, also in About and the crate
  description. If the capital isn't deliberate it should be "Browse and query databases".
- "Open the manual" (a card) and "Read the manual" (in the *New to DbRover?* card) do the same.
- The log console is open by default and takes a third of the window; in the narrow window it
  cuts the *New to DbRover?* card in half.

### 12. Text that wraps or truncates in a narrow window — judgement calls

- The explorer's filter hint, "Filter, or search the server", truncates to "Filter, …".
- The first-launch line "No data sources yet. Add one with +." leaves "+." alone on a line.
- A report's header ("Ready · 1 source · 3 files") runs under its Format/Save/Explain/Run
  buttons.
- The grid's change summary ("1 changed cell · 1 new row · 1 deleted row") wraps under the
  toolbar, splitting "1 new / row".

Each wants a shorter text or a layout that drops the less useful part first; which part is a
judgement.

### 13. Files and their Reload in two places — judgement call

Pages that are a file (Keymap, Custom actions, Exports, and Appearance's `theme.toml`) put
"Read from *file* · Reload" at the top, settings pages put "Saved in *file* · Reload" at the
bottom. Appearance's `theme.toml` block is loose text outside a card, unlike everything else on
the page. One place for the file line, and the theme file in a card, would read better.

### 14. Same words, two meanings — judgement calls

- A SQLite data source has a **Safety** choice with *Read-only* and, under the file, a
  **Read-only** checkbox that opens the file read-only. Two controls named the same in one form.
- SQL Server and Fabric have a **Sign in with** menu and, for an account, **Signed in with**
  choices.
- The problems hint says "can be switched off in View → Settings", where the menus and most of
  the manual write "Settings › Editor".

### 15. Smaller inconsistencies — judgement calls

- Custom actions with no `actions.toml`: the Actions menu holds one grey line, with no way to
  create the file from there (Settings › Custom actions has **Create**).
- The DDL rules dialog's **+ Add** is a text "+", where other add buttons use the Plus icon.
- Export data sources: the *No project* group has no folder icon or checkbox, unlike the
  project groups above it.
- The query history's Before/After table is small unstyled text under the statement.
- The CSV import dialog lays out its options without the cards other dialogs use.
- Data search lists an **Open row** button on every result line, which makes a long result
  dense.

## What changed in this round

| Finding | Change |
| --- | --- |
| 1, 3, 7 | Settings: MCP and project pages built from the shared rows, saved as changed; the footer names the right file; captions that repeated their row |
| 2 | Settings fit a narrow window |
| 4 | Modals no taller than the window |
| 5 | Forms without zebra stripes |
| 6 | Square checkboxes |

Everything marked judgement call above is unchanged, for the owner to decide.
