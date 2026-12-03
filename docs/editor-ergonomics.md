# Editor ergonomics

Status: **built on 2026-12-03** in #780 and the nine layers stacked on it (W21b to W21k);
planned the same day (W21a), its eighteen open questions answered as proposed. What changed on
the way is under [As built](#as-built). The
[roadmap](roadmap.md#well-rounded-track) tracks it as W21 in the well-rounded track. It closes
gap 5 of [the comparison](comparison.md#gaps-worth-closing-soon) (quick open, split editors and
a vim mode) and three issues that belong with it: #227 (toggle line comments), #229 (move the
grid's selection with the arrow keys) and #231 (every fixed key in the manual's Keyboard
shortcuts page).

Someone who spends the day in DbRover spends most of it in a console: typing, running, reading
the grid, going back to the text. Each of these is small, and each one is missed every day by
the people who rely on it elsewhere:

- **Comments:** commenting a few lines out and back in is one of the most used editor keys, and
  the console has none. Today it means typing `-- ` at the start of each line.
- **The grid:** a result's selection moves only with the mouse. Reading a result cell by cell,
  or selecting a block to copy, means reaching for the mouse each time.
- **Finding things:** jumping to a table, a view, a function or a `.sql` file means scrolling
  the explorer or typing in its filter, then clicking. DataGrip's Search Everywhere, TablePlus's
  Open Anything and VS Code's Quick Open all do this from the keyboard in one step.
- **Side by side:** two consoles side by side (production next to staging, a query next to the
  one it replaces) can be had today by dragging a tab to a panel's edge, which few people find,
  and nothing moves between the panes from the keyboard.
- **Vim:** for someone whose fingers know Vim, an editor without it is slow and makes mistakes.
  DataGrip has IdeaVim, Beekeeper Studio, DBX and Tabularis have a vim mode. It is often the
  first thing a terminal user asks for.

W21 adds **Toggle comment** (⌘/), **keys in the grid** (arrows, ⇧ with arrows, ⌘ with arrows,
Page Up and Page Down), **Quick open** (⌘P) for tabs, files, data sources, catalog objects and
commands, **split panes** with keys to make them and move between them, and an optional **vim
mode** in the code editor that consoles and report files share. The manual's Keyboard shortcuts
page lists every key, the fixed ones included.

## The question

Five needs, in this order of how often they come up:

1. **"Comment these lines out."** Several times an hour while working on a query: a `WHERE`
   clause tried without one condition, a statement kept but not run.
2. **"Move through the result with the keys."** Daily for anyone reading rows: the next cell,
   the next row, a block to copy, without the mouse.
3. **"Take me to `order_items`."** Daily in a schema of more than a screen of tables, or a
   folder of more than a screen of files: a name typed in part, and there.
4. **"These two, side by side."** Weekly: two consoles, one on each data source, or a file and
   the console that checks it.
5. **"Let me use my Vim keys."** Daily for those who use Vim; never for the rest. It must cost
   nothing to those who leave it off.

DbRover's version keeps to its own rules. Every new key is in `keymap.toml` unless it is one of
the fixed keys of a list or a field, and those are listed in the manual. Nothing new opens a
connection by itself: Quick open searches what is loaded and what connected data sources can
search on the server. Vim mode is off until it is turned on, and the editor works as it does
today while it is off.

## What the user sees

### Toggle comment

**⌘/** (Ctrl+/ on Linux and Windows) comments out the line the cursor is on, or every line the
selection touches, and uncomments them when they are all comments already, as VS Code and
JetBrains IDEs do. The action is `console.toggle-comment`, rebindable, with a **Code → Toggle
comment** menu item beside **Format SQL**.

```text
Before                              After ⌘/                          After ⌘/ again
SELECT *                            SELECT *                          SELECT *
FROM orders                         FROM orders                       FROM orders
WHERE status = 'paid'       ->      -- WHERE status = 'paid'   ->     WHERE status = 'paid'
  AND total > 100                   --   AND total > 100                AND total > 100
```

- **The marker is the console's language's:** `-- ` in SQL and PartiQL, `#` in Redis commands
  and report files (TOML), `//` in MongoDB's shell syntax, and `#` in Elasticsearch requests. The
  space after `--` is always written, because MySQL and MariaDB need it: `--x` isn't a comment
  there.
- **Where the marker goes:** at the smallest indentation of the lines, so an indented block stays
  aligned (`--   AND`, as above). Blank lines in the selection are left alone.
- **Uncommenting** removes the marker and the one space after it, if there is one. It happens
  when every non-blank line the selection touches starts with the marker after its indentation;
  otherwise the lines that aren't comments are commented, and the ones that are get a second
  marker, as in VS Code, so toggling again gives back exactly what was there.
- **One undo step**, through `CodeEditor::replace_text`, as Format does. The selection stays on
  the same lines.
- **Report files** take the same key, with `#`.

### Keys in the grid

Click a cell, and the grid has the keyboard until a text field or the editor takes it:

| Key | What it does |
| --- | --- |
| ←, →, ↑, ↓ | Selects the next cell that way |
| ⇧ with an arrow | Extends the selection by one cell that way |
| ⌘ with an arrow | Selects the first or last cell of the row or column (the last row loaded) |
| ⇧⌘ with an arrow | Extends the selection to the edge |
| Page Up, Page Down | Selects the cell a screen of rows up or down |

The selected cell is scrolled into view. Reaching the last loaded row loads the next page, as
scrolling to it does. These are fixed keys, like the completion list's, and the manual's Fixed
keys table lists them (W21d).

The grid gets **keyboard focus** of its own: a click on a cell gives it, a click in the editor
or any text field takes it. Space, F2, Enter, ⌘C and ⇧⌘C, which today act when no text field
has focus, then act only on the grid that has focus. Today two consoles side by side (a tab
dragged to a panel's edge) would both act on one Space; with focus, only the one clicked last
does. Editing a cell and pressing ↵ or Esc gives the focus back to the grid, so the arrows go on
from there.

### Quick open

**⌘P** opens a box at the top of the window. Typing part of a name lists what matches, best
first:

```text
+--------------------------------------------------------------------------------------+
| ordit|                                                                               |
+--------------------------------------------------------------------------------------+
| > [table]    order_items             shop › main                                     |
|   [view]     orders_with_items       production › shop › public                      |
|   [function] order_item_total        production › shop › public                      |
|   [file]     order-items-report.sql  ~/work/queries/reports                          |
|   [console]  Console 2               shop                                 open tab   |
+--------------------------------------------------------------------------------------+
| ↵ show in explorer   ⌥↵ open data   ⇧↵ show definition                               |
| production: searched on the server  ·  warehouse: not connected                      |
+--------------------------------------------------------------------------------------+
```

- **What it finds:**
  - **open tabs**: consoles, files, diagrams, reports, the other tabs, by their titles;
  - **files**: the `.sql` files of the query folders, the recent files of **File › Open
    recent**, and the reports;
  - **data sources and projects**, by name;
  - **catalog objects**: tables, views, materialized views, functions and procedures, and on
    the NoSQL engines collections and indices, from every data source the explorer has loaded
    names for. On a connected data source whose engine searches its catalog on the server
    (PostgreSQL, SQLite, Snowflake, Databricks, Redshift: the explorer's **Found on the
    server**), Quick open asks the server too, once typing pauses, so objects the explorer
    hasn't loaded are found;
  - **commands**, after a `>`: every menu item, every keymap action, and every custom action,
    with its key. **⇧⌘P** opens the box with the `>` already typed, as VS Code's command
    palette does.
- **How it matches:** as completion does. A name that starts with the text comes first, then
  names whose letters appear in order with each skip at the start of a word (`ordit` in
  `order_items`, `oit` in `order_item_total`), the tighter first, ignoring case. A text with a
  dot matches `schema.name` (`pub.ord`). Among equal matches, what was picked lately comes
  first, then open tabs, files, catalog objects and data sources, in that order. At most 50 rows
  are shown.
- **What it never does:** connect. A data source that isn't connected is named in the footer,
  and its objects show only if the explorer had loaded them. Nothing typed is sent anywhere but
  to the servers of connected data sources whose explorer already searches on the server.
- **Opening:** ↑ and ↓ move, ↵ opens, Esc closes. What ↵ and ⌥↵ do depends on the row, and the
  footer says it:

  | Row | ↵ | ⌥↵ | ⇧↵ |
  | --- | --- | --- | --- |
  | Open tab | Brings it to the front | — | — |
  | File | Opens it in a console, or brings its console to the front | Opens it in the pane beside | — |
  | Table, view, collection | Shows it in the explorer, selected | Opens its data | Shows its definition |
  | Function, procedure | Shows it in the explorer, selected | — | Shows its definition |
  | Data source | Shows it in the explorer | Opens a new console on it | — |
  | Command | Runs it | — | — |

- **Picked lately** is remembered with the window's layout, so the list starts from it next
  time. An empty box lists the open tabs, then what was picked lately.

### Side by side

The main area can be split into panes, each with its own tabs, as it can today by dragging a
tab to a panel's edge. W21 gives the splits commands and keys:

```text
+--------------+---------------------------------+---------------------------------+
| Explorer     | [Console 1 · production] [x]    | [Console 2 · staging] [x]       |
|              | SELECT count(*) FROM orders     | SELECT count(*) FROM orders     |
|              | WHERE created_at > now() - …    | WHERE created_at > now() - …    |
|              |---------------------------------|---------------------------------|
|              | count                           | count                           |
|              | 18 422                          | 18 397                          |
+--------------+---------------------------------+---------------------------------+
```

| Command | Key | What it does |
| --- | --- | --- |
| **View → Split right** | ⌘\\ | Opens a new console on the focused console's data source in a pane to the right of the focused one, making the pane if there is none |
| **View → Split down** | none | The same, below |
| **View → Move tab to next pane** | none | Moves the focused tab into the next pane, making one to the right if there is only one |
| **View → Focus pane 1** to **4** | ⌘1 to ⌘4 | Focuses the first to fourth pane of the main area, left to right, then top to bottom |

- **Split right** needs a console to be focused; with any other tab in front it is disabled, and
  its tooltip says why. It opens a new console rather than the same one twice (see [What stays
  out](#what-stays-out)).
- **New consoles and opened files** go to the focused pane of the main area. Today they go to
  the first pane found, which is the same while there is one.
- **⌥-click** on a file in the query folders opens it in the pane beside, as ⌥↵ does in Quick
  open, and a file's menu gains **Open to the side**.
- The explorer and the log console are not panes of the main area: the keys never move focus to
  them.
- A pane whose last tab closes goes away, as it does today. The layout is saved with the window,
  as today.

### Vim mode

**Settings › Editor › Vim mode** (or the `editor.toggle-vim` action, which has no key until one
is given) turns it on for every console and report file. Off by default. When it is on:

```text
+--------------------------------------------------------------------------------------+
| ▶ Run  ■  Explain  Format         production · Careful        NORMAL   2d            |
+--------------------------------------------------------------------------------------+
|  1  SELECT id, total                                                                 |
|  2  FROM orders                                                                      |
|  3  WHERE █tatus = 'paid';                                                           |
|  4                                                                                   |
|  5  SELECT * FROM customers;                                                         |
|  :%s/status/state/g                                                                  |
+--------------------------------------------------------------------------------------+
```

- **The mode** shows at the right of the console's toolbar (`NORMAL`, `INSERT`, `VISUAL`,
  `VISUAL LINE`, `REPLACE`), with a command typed so far (`2d`). In normal mode the cursor is a
  block over a character; in insert mode it is the line it is today.
- **The command line** (`:` and `/`, `?`) opens at the bottom of the editor, where the find bar
  opens; ↵ runs it, Esc leaves it.
- **DbRover's keys stay DbRover's:** every key bound in `keymap.toml` is taken before Vim sees
  it, so ⌘↵ runs and ⌥⌘L formats in every mode. On macOS this costs Vim nothing, since its keys
  are Ctrl and DbRover's are ⌘. On Linux and Windows, where DbRover's `cmd` is Ctrl, Ctrl+F,
  Ctrl+O, Ctrl+S, Ctrl+G and the others bound there go to DbRover; unbinding them in
  `keymap.toml` gives them to Vim. Settings › Editor says so beside the tick box.
- **Completion and snippets** work in insert mode as today. Esc closes the completion list
  first; a second Esc leaves insert mode.
- **Esc in normal mode** keeps the focus in the editor, which egui would otherwise give up.
- **Relative line numbers**, an option under Vim mode, numbers the lines from the cursor's.

[Vim mode's coverage](#vim-modes-coverage) says what it covers and what it doesn't.

### The keyboard shortcuts page

[Keyboard shortcuts](../book/src/shortcuts.md) lists every key DbRover answers to:

- the keymap's defaults, with W21's new actions;
- the **Fixed keys** table, completed: it has the completion list, snippet fields, cell editing
  and the find bar already, and gains Enter in the grid's filter, the grid's new keys, Quick
  open's keys, any other list's keys found while writing it, and what Tab and Esc do in the
  editor;
- **Dialogs**, made accurate: every dialog that Esc closes, by name, rather than three examples,
  and the ones it doesn't close (a confirmation that is running, the password prompt while it
  checks), with why;
- **Vim mode**, with a link to the console chapter's section that lists what it covers.

## Vim mode's coverage

Measured against what users of IdeaVim (in DataGrip and the other JetBrains IDEs, [J32] in the
comparison) and VS Code's Vim extension reach for daily. Both cover most of Vim's editing
model, read a `~/.ideavimrc` or settings for mappings, and emulate a few Vim plugins (surround,
commentary, easymotion). W21 covers the editing model people use every day and leaves out what a
single SQL buffer has little use for. The manual's
[Vim mode](../book/src/consoles.md#vim-mode) section lists what W21 covers and where it differs
from Vim; it was written from this table and the Vim cases, not checked line by line against
the two extensions' manuals.

| Area | W21 | Notes |
| --- | --- | --- |
| **Modes** | Normal, insert, visual (`v`), visual line (`V`), replace (`R`) | Visual block (`Ctrl-V`) stays out: egui's text editor has one selection. |
| **Entering insert** | `i a I A o O s S C`, `c{motion}`, `gi` | |
| **Motions** | `h j k l`, `w b e ge W B E gE`, `0 ^ $ g_`, `gg G {n}G`, `f F t T ; ,`, `%`, `{ }`, `( )`, `H M L` | `( )` move by statement rather than by sentence (below). Arrows and Home/End work as motions too. |
| **Scrolling** | `Ctrl-D Ctrl-U Ctrl-F Ctrl-B Ctrl-E Ctrl-Y`, `zz zt zb` | Where the keymap leaves the Ctrl key free (above). |
| **Operators** | `d c y`, `< >`, `gu gU g~`, `gc` (toggle comment), `J gJ` | `gc{motion}` and `gcc` are commentary's keys, mapped to W21b's toggle. `=` and `gq` aren't mapped: Format SQL has its key. |
| **Text objects** | `iw aw iW aW`, `i" a" i' a'`, `` i` a` ``, `i( a( ib ab i[ a[ i{ a{ iB aB`, `ip ap`, `is as` | `is` and `as` are **the statement** at the cursor, as DbRover splits statements, in place of Vim's sentence. |
| **Small edits** | `x X r ~ D Y p P gp gP`, `Ctrl-A Ctrl-X` on numbers | |
| **Counts** | Before any motion, operator, edit or `.`: `3w`, `d2w`, `2dd`, `5x`, `3.` | |
| **Registers** | Unnamed `"`, `0` (last yank), `1`–`9` (deletes, shifted), `-` (small delete), `a`–`z` (`A`–`Z` append), `+` and `*` (the system clipboard), `_` (none) | An option ties the unnamed register to the system clipboard, as Vim's `clipboard=unnamedplus` does. Off by default. |
| **Undo** | `u`, `Ctrl-R`, `U` left out | One undo step per change, an insert session being one change; ⌘Z and ⇧⌘Z use the same history. |
| **Repeat** | `.` with counts | Repeats the last change: an operator with its motion or text object, an edit, or an insert session's text. |
| **Search** | `/ ? n N * #`, `g* g#` | Rust's regular expressions, not Vim's (`\<` is `\b`). Smart case: all lower case ignores case. Matches are highlighted as the find bar's are; `:noh` clears them. |
| **`:` commands** | `:w`, `:q`, `:q!`, `:wq`, `:x`, `:{n}`, `:s`, `:%s`, `:'<,'>s` with `g` and `i` flags, `:noh` | `:w` saves as ⌘S does; `:q` closes the tab, asking as closing it asks. `:s` uses the find bar's replacement, with `$1` for groups. |
| **Insert-mode keys** | `Ctrl-W`, `Ctrl-U`, `Ctrl-R {register}`, `Ctrl-O {command}` | |
| **Panes** | `Ctrl-W h j k l`, `Ctrl-W w` | Move between W21e's panes. |
| **Marks** | Left out | `m{a-z}` and `` `{a-z} `` would have to follow every edit; a single query buffer has little use for them. |
| **Macros** | Left out | `q{a-z}` and `@{a-z}`: question 14. |
| **Mappings and a vimrc** | Left out | No `:map`, `inoremap jk <Esc>` or `~/.vimrc`: question 15. |
| **Plugins** | Commentary's `gc` only | No surround, easymotion or sneak. |
| **Folds, buffers, tabs, `:e`, `:set`** | Left out | Files open through DbRover; `:set` options are settings. |

Vim's keys are read as the characters they type (egui's text events), so `{` on a keyboard
where it is ⌥8 is still `{`, and as named keys only for Esc, Enter, Backspace, the arrows and
Ctrl with a letter.

## How it's built

- **`dbrover-language`:** `QueryLanguage::line_comment()`, the marker each language's lexer
  already reads (`--`, `#`, `//`).
- **`dbrover-app::code_editor`:**
  - `CodeEditor::toggle_line_comment(marker)`, pure on the text and selection, replacing the
    text as one undo step.
  - `fuzzy`: completion's `match_quality` moved out of `console/completion/ranking.rs`
    unchanged, for completion and Quick open to share.
  - `vim/`, a state machine with no egui in it: `Vim` (mode, the keys typed so far, registers,
    the last change, the last search, the last `f`/`t`), `keys` (egui's events into Vim's
    keys), `parse` (keys into a `Command`: a motion, an operator with a motion or text object,
    an edit, a mode change, a `:` command), `motion` and `text_object` (pure functions over the
    text and a byte offset), and `apply` (a `Command` on the text and selection, giving the
    edit, the new selection, the registers' changes and the requests for the owner: save,
    close, toggle comment, search, focus a pane).
  - `history`: in vim mode, the editor's own undo history (text and selection before each
    change, at most 100), used by `u`, `Ctrl-R`, ⌘Z and ⇧⌘Z, whose events are taken from egui's
    text editor; Format, Toggle comment and a reload record into it too. Off vim mode, egui's
    history stays as today.
  - `edit()`: in vim mode, takes the frame's key and text events away from the `TextEdit` before
    it is drawn, except in insert mode, where it takes only Esc and the Ctrl keys Vim answers;
    paints the block cursor over the character at the cursor and hides egui's (its
    `TextCursorStyle` with no width); keeps Esc from giving up the focus (`TextEdit::event_filter`
    with `escape` set); draws the command line.
- **`dbrover-app::console` and `reports`:** the toggle action in both editors' action lists;
  the mode in the console's toolbar; the owner's answers to Vim's requests.
- **`dbrover-app::console::grid`:** `GridView::move_selection(direction, extend, to_edge)`,
  pure and clamped, and a focus `Id` for the grid, locked against egui moving focus with the
  arrows (`Memory::set_focus_lock_filter`); `results.rs` acts on keys only when the grid has
  focus.
- **`dbrover-app::quick_open`:** `QuickOpen` (the box's state), `Entry` (what can be found, with
  its kind, label, place and what ↵, ⌥↵ and ⇧↵ do), `index(…) -> Vec<Entry>` from the dock, the
  query folders, the recent files, the reports, the data sources, the explorer's catalogs and
  the menus, and `rank(entries, text, picked) -> Vec<Entry>`, pure. The server search reuses
  `Command::SearchCatalog`, under the explorer's pause and limit, on open connections only.
- **`dbrover-app::workspace`:** `split(layout, direction, tab)`, `move_to_next_pane`,
  `focus_pane(n)` and `panes_in_reading_order`, over egui_dock's tree; `open_in_main_area` uses
  the focused pane.
- **`dbrover-app::keymap`:** the new actions: `console.toggle-comment` (⌘/), `app.quick-open`
  (⌘P), `app.commands` (⇧⌘P), `view.split-right` (⌘\\), `view.split-down`,
  `view.move-to-next-pane`, `view.focus-pane-1` to `-4` (⌘1 to ⌘4), and `editor.toggle-vim`.
- **`dbrover-store`:** an `[editor]` table in `settings.toml`: `vim`, `vim_system_clipboard`,
  `relative_line_numbers`, each written only when it differs from the default.
- **`arboard`**, already in the build through eframe, as a direct dependency for reading the
  system clipboard for `"+p`: egui only hands the app the clipboard on ⌘V.

Nothing new in the engine, the drivers, the MCP server or the command line.

## Settings

```toml
[editor]
vim = true                     # vim mode in consoles and report files; default false
vim_system_clipboard = true    # yanks and deletes go to the system clipboard; default false
relative_line_numbers = true   # with vim mode; default false
```

They are on **Settings › Editor**, under a new **Keys** heading, above Format and Problems, and
the settings search finds them by *vim*, *clipboard* and *relative*.

## Testing in CI

Every layer is tested with what CI already runs. No job or service is added.

- **Toggle comment:** table-driven tests in `console/tests.rs` beside
  `inserts_a_statement_on_a_line_of_its_own_at_the_cursor`: one line, a selection over several,
  uncommenting, mixed lines, blank lines, indentation, each language's marker, and one undo
  step.
- **The grid:** unit tests beside `copies_a_selected_rectangle_in_display_order_as_tsv` for
  moving, extending, the edges and clamping; a kittest test that two consoles side by side each
  move only when clicked, and that Space opens the value panel of the focused one only.
- **Quick open:** `rank` table-driven (prefix before fuzzy, word starts, the dot, recency, kind
  order, the limit); `index` from a fixture of tabs, folders and catalogs; kittest tests on the
  SQLite shop fixture that ⌘P, `ordit` and ↵ selects `order_items` in the explorer, ⌥↵ opens
  its data, `>format` runs Format SQL, and a data source that isn't connected is named and not
  connected.
- **Splits:** `workspace` tests on egui_dock trees (split, move, focus by number, reading
  order, the last tab of a pane closing it); a kittest test of ⌘\\ and ⌘1/⌘2.
- **Vim:** table-driven tests of keys in, text, cursor and mode out (`"abc def|"`, `"bdw"`,
  `"abc |"`), one table per area (motions, operators, text objects, counts, registers, `.`,
  undo, search, `:` commands). Each case's expected result was checked in Vim; a test runs every
  case through Vim itself (`vim -Nu NONE -es`) when `DBROVER_TEST_VIM` is set, which the Linux
  job sets, so a case written wrong fails there (question 16). Kittest tests that keys reach the
  machine, that ⌘↵ still runs in normal mode, that Esc keeps the focus, and the block cursor's
  picture.
- **The manual:** `mdbook build book`, link check included.

## Options weighed

### A vim mode of DbRover's own, or a crate

No crate is known to offer a Vim editing model that sits in front of an egui `TextEdit` (a
search of crates.io is *to check* when W21h starts). The editors that have one (Helix, Zed,
Lapce) build it into their own buffer and view, and taking one out would bring its buffer type
with it. A state machine over a `String` and a byte range is a
few thousand lines, easy to test without a window, and fits the `CodeEditor` that consoles and
report files share.

### Keys before Vim, or Vim before the keymap

Letting Vim have every key would make it closest to Vim, and break ⌘↵ on Linux and Windows for
nobody's benefit on macOS. The keymap first keeps DbRover's keys working in every mode and
leaves the choice to `keymap.toml`, which IdeaVim's "handler" settings and VS Code's
`vim.handleKeys` also leave to the user.

### Its own undo history, or egui's

egui's text editor records an undo point once the text has stayed the same for a moment, so a
Vim change could take one undo or three. A history of DbRover's own makes one change one step,
which `u` and `.` need. Using it only in vim mode keeps everyone else's undo as it is.

### Split right: a new console, the same one twice, or moving the tab

Showing one console twice needs two cursors, two scroll positions and one result shown in two
places, over one text: a change to how a console is drawn throughout. Moving the focused tab
leaves the pane it left empty when it was alone, which is when splitting is most often asked
for. A new console on the same data source gives two editors side by side in one key, the case
asked for most; **Move tab to next pane** covers putting two open files side by side.

### Quick open as the explorer's filter, or a box of its own

The filter box filters the tree in place and leaves the explorer showing the result, which is
what it is for. Quick open lists across tabs, files, objects and commands at once, ranked, and
goes away once something is picked; folding both into one box would make neither good.

## Layers

1. **W21a — The plan:** this design, the roadmap's entry, and the comparison's gap 5 pointing at
   it, with its stale W16 and W19 mentions fixed.
2. **W21b — Toggle comment (S):** `console.toggle-comment` with ⌘/, `QueryLanguage::line_comment`,
   `CodeEditor::toggle_line_comment`, in consoles and report files, **Code → Toggle comment**,
   the shortcuts page's row. Closes #227.
3. **W21c — Keys in the grid (S–M):** `GridView::move_selection`, the grid's focus, the arrows,
   ⇧, ⌘ and Page keys, scrolling the cell into view; Space, F2, Enter and ⌘C on the focused grid
   only. Closes #229.
4. **W21d — Every key in the manual (S, docs):** the Fixed keys table completed with what exists
   after W21c, the Dialogs section made accurate. Closes #231. Later layers add their own keys
   to the page as they land.
5. **W21e — Split panes (M):** the split, move and focus commands and keys, the View menu's items
   on both menu bars, new consoles in the focused pane, ⌥-click and **Open to the side** on
   files.
6. **W21f — Quick open (M):** the box, `index` and `rank`, the shared `fuzzy` module, tabs,
   files, reports, data sources and commands (`>`, ⇧⌘P), what was picked lately.
7. **W21g — Quick open's catalog objects (M):** tables, views, routines, collections and indices
   from the explorer's catalogs and the server search; ↵, ⌥↵, ⇧↵ on them; the footer.
8. **W21h — The vim machine (L, no UI):** `code_editor::vim` with modes, motions, operators, text
   objects, counts, registers, `.` and its own undo history, table-tested, and the check against
   Vim. Nothing is wired to the editor yet.
9. **W21i — Vim in the editor (M):** taking the events, the block cursor, the mode in the
   toolbar, Esc keeping the focus, the clipboard registers, `[editor]` in `settings.toml`,
   Settings › Editor › Keys, `editor.toggle-vim`, relative line numbers.
10. **W21j — Vim's search and command line (M):** `/ ? n N * #`, the command line, `:w :q :wq :x
    :{n} :s :%s :noh`, `Ctrl-W` between panes.
11. **W21k — Manual and demo note (S, docs):** the console chapter's Vim mode section with its
    coverage, Quick open and panes in [The explorer](../book/src/explorer.md) and
    [Install and first launch](../book/src/install.md#the-layout), the shortcuts page brought
    together, pictures from new scenes (`quick-open`, `split-panes`, `vim-mode`), the comparison's
    rows marked built, the roadmap's demo note, and the exit as a kittest test, `w21_exit`.

Each layer compiles and passes on its own, with tests in the binaries CI already runs. W21b to
W21d don't depend on each other and could merge in any order; the stack keeps the order above.

**Exit:** on the SQLite shop fixture, ⌘/ on two selected lines comments them with `-- ` and ⌘/
again gives the text back, in one undo step each. Clicking a cell and pressing ↓ ↓ ⇧→ selects
two cells of the third row, and ⌘C copies them. ⌘P, `ordit`, ↵ selects `order_items` in the
explorer; `>format` runs Format SQL. ⌘\\ opens a second console on the shop to the right; ⌘1 and
⌘2 move between them; ↓ moves only the grid of the console clicked last. With vim mode on, `dap`
deletes a statement and its blank line, `u` brings it back, `.` after `ciwfoo<Esc>` changes the
next word too, `/order` then `n` goes to the second match, `:w` saves a file console, and ⌘↵
still runs. With vim mode off, the editor's keys and undo are what they were before W21.

## Decisions

The eighteen open questions below were answered on 2026-12-03, all as proposed; the rest are
confirmed as their layers are built.

| Question | Proposed | Consequence |
| --- | --- | --- |
| Toggle comment's key and marker | **⌘/, the language's line marker, `-- ` with the space** | The key every editor uses; MySQL's comments work. |
| Mixed lines | **Comment them all; uncomment only when all are comments** | Toggling twice gives back the text, as in VS Code. |
| Grid keys | **Arrows, ⇧, ⌘ and Page keys, fixed; the grid has focus of its own** | Keys act on one grid, also side by side. |
| Quick open's key and reach | **⌘P; tabs, files, data sources, catalog objects, and commands after `>`** | One box for everything a name finds. |
| Quick open and connections | **Never connects; asks the server only where the explorer does** | Typing a name costs nothing on a data source left closed. |
| ↵ on a table | **Shows it in the explorer; ⌥↵ opens its data; ⇧↵ its definition** | Jumping never runs a query, which costs money on BigQuery or Snowflake. |
| Unloaded levels | **Not loaded by Quick open** | The footer says which data sources weren't searched on the server. |
| Split right | **A new console on the same data source, in a pane to the right** | Two editors side by side in one key. |
| Pane keys | **⌘\\ to split, ⌘1–⌘4 to focus** | VS Code's keys; rebindable. |
| Vim's reach | **The everyday editing model; no visual block, marks, macros, mappings or plugins but `gc`** | A mode that feels right in a SQL buffer, within one track. |
| Vim and DbRover's keys | **The keymap first** | ⌘↵ works in every mode; `keymap.toml` decides conflicts. |
| Vim's editors | **Consoles and report files** | One-line fields stay as they are. |
| Undo in vim mode | **DbRover's own history, one step per change** | `u` and `.` behave as in Vim; others keep egui's undo. |
| Clipboard | **`+` and `*` are the clipboard; the unnamed register only if asked** | Yanking doesn't overwrite the clipboard unless chosen. |
| `is` / `as` | **The statement at the cursor** | `das` deletes a statement, which SQL needs more than a sentence. |
| Tests against Vim | **Every case run through `vim -es` in the Linux job** | A case written from memory can't pass wrong. |

## Risks

- **Vim's events and egui's text editor.** Taking events away from a `TextEdit` before it draws
  depends on how egui reads them in 0.36 (*to check* in W21i: IME composition, key repeat, and
  whether `TextEdit` reads anything from `InputState` that isn't an event). The machine has no
  egui in it, so if a later egui changes this, only `edit()`'s wiring changes.
- **Undo with two histories.** In vim mode, ⌘Z must never reach egui's history, or two
  histories would disagree. The events are taken in one place and a kittest test presses ⌘Z
  after a vim change and after typing in insert mode.
- **Expectations of Vim.** Each Vim user has their own habits, and a missing key feels like a
  bug. The manual lists what is covered, and the coverage table above is what the layers
  build; anything else is a new issue, not a fix.
- **⌘\\ and ⌘/ on other keyboard layouts.** On layouts where `\` or `/` need ⌥ or ⇧ (Spanish,
  German, French), egui may read a different key (*to check* in W21b and W21e). Both are
  rebindable, and the manual says so. 1Password's autofill uses ⌘\\ system-wide by default on
  macOS (*to check*), which would take it before DbRover sees it; question 9 kept ⌘\\, with
  the manual saying how to rebind it.
- **Server searches from Quick open.** Each pause in typing asks each connected server that
  searches its catalog. They reuse the explorer's pause and limit, and only one search per data
  source is in flight; a new one replaces the last.
- **Focus in the grid.** Giving the grid focus changes when Space, F2, Enter and ⌘C act: after a
  click on a cell, as today, but no longer after a click elsewhere that left nothing focused.
  The kittest tests that cover these keys today must keep passing unchanged, or show the change.

## What stays out

- **The same console in two panes** (question 7): two views of one text.
- **Visual block, multiple cursors, marks, macros, mappings and a vimrc** (questions 14 and 15).
- **A vim mode in one-line fields**: the grid's filter, the find bar, the dialogs' fields.
- **Emacs keys, or keys copied from DataGrip or VS Code as a set**: the keymap is the way to
  have another tool's keys.
- **Quick open over columns, Redis keys or rows**: columns would swamp the list, and keys and
  rows are data; [Search data](../book/src/data-search.md) is for data.
- **Opening connections from Quick open.**
- **Panes outside the main area**, or a console floating in a window of its own.

## As built

Where W21 differs from the page above, layer by layer. The manual describes what was built.

- **Split panes (W21e).** Panes are numbered in egui_dock's tree order, a split's left or upper
  side first, not strictly left to right and then top to bottom.
- **Quick open (W21f, W21g).**
  - `>` lists the menus' commands and the custom actions, not the keymap's console actions (run,
    explain and the rest), which act on a focused editor.
  - Kinds rank tab, file, report, object, data source, project. A console named after its data
    source (`shop`) therefore comes before the data source `shop` until that is picked once.
  - **Show in explorer** clears the explorer's filter and unfolds the project.
- **The Vim machine (W21h).**
  - `is`, `as`, `(` and `)` use DbRover's statements; `gc` uses the language's line comment.
  - `J` puts one space between the lines (no `'joinspaces'`); `Ctrl-A` and `Ctrl-X` count in
    decimal only.
  - No autoindent on `o`, `cc` or Enter; `>` and `<` shift by four spaces.
  - A visual change repeated with `.` covers as many lines or characters from the cursor.
- **Vim in the editor (W21i).**
  - The machine does all the typing in insert mode; egui's text edit gets only ⌘ shortcuts with
    no Vim meaning, such as ⌘A. Tab types a tab. Text from an input method is typed, and `.`
    may not repeat it exactly as Vim would.
  - ⌘Z, ⇧⌘Z and ⌘Y are Esc then `u` or `Ctrl-R`, so undoing while typing leaves insert mode.
  - ⌘C and ⌘X in visual mode are `"+y` and `"+d`; ⌘V is typed while typing, `"+P` in normal
    mode and `"+p` over a visual selection.
  - A drag selects in visual mode, a click leaves it, and a click while typing only moves.
  - The mode shows at the right end of the console's toolbar; a report shows it above its
    editor, since a report's toolbar has no status area.
  - `H`, `M`, `L` and the scroll keys count rows on screen, so a wrapped line counts per row.
  - On Linux and Windows the windowing layer turns Ctrl-C, Ctrl-X and Ctrl-V into copy, cut and
    paste, so Vim's meanings for them don't reach the editor there; the keymap's Ctrl shortcuts
    come first too. The manual says so.
- **Search and the command line (W21j).**
  - The command line opens above the editor, where the find bar opens; this page said at the
    bottom, but the find bar is at the top.
  - Patterns and replacements are Rust's regular expressions (`\b`, `(…)`, `$1`), not Vim's.
  - A search isn't an operator's motion (`d/foo↵`); `dn` is. No count before `/`.
  - `:x` always writes, as `:wq` does; Vim writes only when the text changed.
  - `:q!` skips the unsaved-changes question but still asks about rolling back an open
    transaction.
  - `:s` uses smart case unless given `i`; `*` and `#` ignore case, as Vim's do.
  - `:{n}` past the last line says *Invalid range* and stays, as Vim does.
  - No `:e`, `:sp`, `:vs`, `:set`, marks or `:g`.
  - A click in the editor closes an open command line, as in Vim.
- **The exit (W21k)** is a kittest test through the whole app, `w21_exit`. It checks that ↓
  moves only the grid clicked last as far as the clipboard shows it: the cell copied after ↓ is
  the second console's.

## Open questions

Answered 2026-12-03: all eighteen as proposed. Kept as they were asked.

1. **Toggle comment's behaviour on mixed lines.** Comment every line when any isn't a comment
   (VS Code; toggling twice gives back the text), or uncomment those that are and comment the
   rest line by line? **Recommended: comment them all**, uncommenting only when every non-blank
   line is a comment.
2. **Toggle comment in report files.** Same key with `#`, or consoles only? **Recommended: report
   files too**, since both use the same editor and its action list.
3. **The grid's keys.** Arrows, ⇧ with arrows, ⌘ with arrows to the edge and Page Up/Down, as
   fixed keys; or also Tab and ⇧Tab to the next and previous cell, as a spreadsheet does?
   **Recommended: without Tab**, which egui uses to move between widgets and which a grid that
   edits cells would later want for moving between them while editing.
4. **Quick open's key.** ⌘P, as VS Code, Sublime Text and others; or ⇧⌘O, DataGrip's Go to file?
   And ⇧⌘P for commands? **Recommended: ⌘P and ⇧⌘P.** ⌘O stays Open file, and ⌘P has no other
   use in DbRover, which prints nothing.
5. **What Quick open finds.** Tabs, files, data sources and projects, catalog objects and, after
   `>`, commands; or only catalog objects and files, as the comparison's gap names them?
   **Recommended: all of them**, since the menus are data already and one box is easier to learn
   than two.
6. **↵ on a table.** Show it in the explorer (⌥↵ opens its data, ⇧↵ its definition); or open its
   data, as DataGrip's navigation opens an object's editor? **Recommended: show it in the
   explorer**, so jumping never runs a query; opening data is one key more.
7. **Split right.** A new console on the focused console's data source in a pane to the right;
   or the same console shown twice; or the focused tab moved? **Recommended: a new console**,
   with **Move tab to next pane** for open files and the same console twice left out of W21.
8. **Unloaded catalog levels.** When the engine can't search on the server (MySQL, SQL Server,
   ClickHouse, …), have Quick open load a connected data source's unloaded schemas (up to a
   limit) so their objects are found; or search only what the explorer has loaded, and say so?
   **Recommended: only what is loaded**, as the explorer's filter does, with the footer saying
   which data sources weren't searched whole. Loading behind the user's back can be slow and
   costly on a large catalog.
9. **The split keys.** ⌘\\ to split right (VS Code's, but 1Password's autofill default on
   macOS) and ⌘1 to ⌘4 to focus a pane; or no default for split right, the menu item only?
   **Recommended: ⌘\\ and ⌘1 to ⌘4**, with the manual saying how to rebind ⌘\\ where another
   app takes it.
10. **Vim's reach.** The coverage table above: the everyday model, without visual block, marks,
    macros, mappings or plugins but commentary's `gc`; or less (motions and operators only, no
    registers or `:`); or more? **Recommended: the table as written.**
11. **Vim and DbRover's keys.** Every key the keymap binds is DbRover's, so on Linux and Windows
    Ctrl+F and the others don't reach Vim until unbound; or Vim takes its Ctrl keys in normal
    mode? **Recommended: the keymap first**, which keeps ⌘↵ and the others working in every mode
    and leaves the choice to `keymap.toml`.
12. **`is` and `as`.** The statement at the cursor, in place of Vim's sentence; or Vim's sentence?
    **Recommended: the statement**, with `(` and `)` moving by statement too.
13. **Undo in vim mode.** A history of DbRover's own, one step per Vim change, shared with ⌘Z, in
    vim mode only; or the same history for every editor, also with vim mode off? **Recommended:
    vim mode only**, so nobody else's undo changes in W21.
14. **Macros.** `q{a-z}` to record and `@{a-z}` to play, `@@` again; in W21 or later?
    **Recommended: later, if asked.** They need the keys typed recorded as data and replayed
    through the machine, which is small, but nobody has asked, and `.` covers most repeats.
15. **Mappings.** A `[editor.vim]` table of insert-mode mappings (`jk = "<Esc>"`) and normal-mode
    ones; or none? **Recommended: none in W21.** `jk` to leave insert mode is the one people ask
    for most, and could come alone later.
16. **Checking cases against Vim.** Run every vim test case through `vim -Nu NONE -es` in the
    Linux CI job, so expected results are Vim's own; or trust the cases as written?
    **Recommended: run them through Vim**, which the runners' image has (*to check*), skipped
    with a message where `DBROVER_TEST_VIM` isn't set. It adds seconds to one job.
17. **The clipboard.** `+` and `*` registers are the system clipboard, and an option
    (`vim_system_clipboard`) makes the unnamed register the clipboard too, off by default; or on
    by default, so `y` and `p` work with other apps at once? **Recommended: off by default**, as
    in Vim, IdeaVim and VS Code's Vim, so `dd` doesn't overwrite what was copied elsewhere.
18. **Which editors.** Consoles and report files, which share the code editor; or consoles only?
    **Recommended: both.**
