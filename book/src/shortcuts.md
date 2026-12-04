# Keyboard shortcuts

On Linux and Windows, read Ctrl wherever this page says ⌘.

## Defaults

| Shortcut | Action | Works while |
| --- | --- | --- |
| ⌘↵ | Run the selection, or the statement at the cursor | the console's editor has focus |
| ⇧⌘↵ | Run every statement in the console | the editor has focus |
| ⌥⌘↵ | Run the statement at the cursor straight into a file | the editor has focus |
| ⌥⌘E | Explain the statement at the cursor | the editor has focus |
| ⇧⌥⌘E | Run the statement at the cursor and explain what each step did (PostgreSQL, MySQL 8.3 and later, MariaDB, SQL Server) | the editor has focus |
| ⌘. | Cancel the running statement, or discard rows not yet loaded | the editor has focus |
| ⌃Space | Suggest names and keywords at the cursor | the editor has focus |
| ⌥⌘L | Format the selection, or the statement at the cursor | the editor has focus |
| ⇧⌥⌘L | Format every statement in the console | the editor has focus |
| ⌘/ | Comment out the lines the selection touches, or uncomment them | the editor of a console or a report file has focus |
| F8 | Go to the next error or warning | the editor has focus |
| ⇧F8 | Go to the previous error or warning | the editor has focus |
| ⌘F | Find in the console | the editor or the find bar has focus |
| ⌥⌘F | Find and replace in the console | the editor or the find bar has focus |
| ⌘G, F3 | Go to the next match | the editor or the find bar has focus |
| ⇧⌘G, ⇧F3 | Go to the previous match | the editor or the find bar has focus |
| ⌘, | Open the settings | always |
| ⌘P | [Quick open](explorer.md#quick-open): go to a tab, file, report, table or data source by its name | always |
| ⇧⌘P | Quick open on the menus' commands, to run one by its name | always |
| ⌘O | Open a `.sql` file in a new console | always |
| ⌘\\ | Open a new console on the same data source in a pane to the right | a console's tab is selected |
| ⌘1 to ⌘4 | Focus the first to the fourth pane of tabs | always |
| ⌘S | Save the console to its `.sql` file | a console's tab is selected |
| ⇧⌘S | Save the console to a new `.sql` file | a console's tab is selected |
| Space | Show the selected cell's whole value | the grid has focus |
| F2, Enter | Edit the selected cell | the grid has focus |
| ⌘C | Copy the selected cells | the grid has focus |
| ⇧⌘C | Copy the selected cells with their column names | the grid has focus |

A click on a cell gives the grid the keys, until a click in the editor or a text field takes
them; with two consoles side by side, the grid's keys act on the one clicked last.

Console shortcuts are taken before the editor sees them, so ⌘↵ runs a statement instead of
inserting a new line, also in [Vim mode](consoles.md#vim-mode). **History**, **Commit**,
**Rollback**, **Split down**, **Move tab to next pane**, **Search data** and **Vim mode** have no
shortcut by
default, nor do the grid's
**Copy as** formats (`grid.copy-as.csv`, `.tsv`, `.markdown`, `.json`, `.jsonl`, `.html`,
`.sql-insert` and `.sql-update`); give any of them one in `keymap.toml`.

On a Mac the menu bar adds the keys every Mac app has: ⌘Q quits, ⌘H hides DbRover, ⌥⌘H hides
the other apps, ⌘M minimizes the window and ⌃⌘F enters full screen. They aren't in
`keymap.toml`.

## Changing them

Shortcuts live in `keymap.toml`, next to `data_sources.toml` (see
[Where DbRover keeps its files](files.md)). **Settings › Keymap** (**View → Keymap…** opens it)
lists every action with its id, its shortcuts and what it does, in a card for each part of
DbRover, with your [custom actions](customising.md) last. At the top of the page:

- **Create keymap.toml** writes a file listing every action with its default, commented out. It
  never replaces a file that exists.
- **Reload** applies your edits without restarting DbRover.

![The Keymap page in Settings](images/settings-keymap.png)

Searching the settings finds shortcuts too: *format* lists the Format and Format all keys
beside the formatting settings.

In the file, list only the actions you want to change:

```toml
[bindings]
"console.run" = "cmd+r"                    # one shortcut
"console.explain" = ["cmd+alt+e", "f5"]    # or several
"console.cancel" = []                      # or none
```

A shortcut is modifiers and a key joined by `+`, ignoring case. `cmd` is ⌘ on macOS and Ctrl
elsewhere; `ctrl` is the Control key everywhere; `alt` (or `option`) and `shift` are what they
say. Keys are letters, digits, `enter`, `space`, `tab`, `escape`, `f1` to `f35`, `period`,
`comma`, `pagedown` and so on, or the character itself (`cmd+.`).

Your own actions from `actions.toml` are bound the same way, as `custom.<id>`; see
[Actions, snippets and themes](customising.md#keys-and-the-actions-menu). So is copying as one
of your own export formats, as `export.<id>`; see
[Your own export formats](export-formats.md#where-they-appear).

A mistake doesn't cost you the rest of the file: an unknown action, a shortcut that can't be
read, or one that two actions share, is skipped and listed as a problem at the top of the
Keymap page, and the status bar shows **keymap.toml: N problems**, which opens the page. A file that isn't valid TOML keeps every
default and shows why.

## Editing text

The SQL editor and the other text fields use the usual editing keys; with
[Vim mode](consoles.md#vim-mode) on, the editor takes Vim's instead:

| Shortcut | Action |
| --- | --- |
| ⌘A | Select all |
| ⌘C, ⌘X, ⌘V | Copy, cut, paste |
| ⌘Z, ⇧⌘Z | Undo, redo |
| ⇧ with arrow keys | Extend the selection |
| ⌥← / ⌥→ (Ctrl on Linux and Windows) | Move by word |

## Dialogs

**Esc** closes every dialog without doing anything, as **Cancel** does. Among them: the data
source dialog, a delete or roll-back confirmation, the "Run anyway?" check, a password or SSH
host key prompt, **Run a program?**, **Parameter values**, the export, import, CSV import, dump
and restore dialogs, **DDL rules**, a project's, a new query's or a report's name, the tables to
search, a new diagram, the unsaved changes question when quitting, **About** and the update
notice. Clicking outside a dialog closes it too.

**Tab** and **⇧Tab** move between a dialog's fields and buttons, and **Space** or **↵** presses
the button that has focus.

Floating windows, such as **Create table** and **Modify table** and a program's output, stay
open beside your work until you close them with the × in their title bar.

## Fixed keys

These keys can't be changed in `keymap.toml`:

| Key | Where | What it does |
| --- | --- | --- |
| Tab, ⇧Tab | The editor of a console or a report file | Indents, or removes a level of indentation |
| Esc | The editor | Leaves it, so the keys go back to the app; in [Vim mode](consoles.md#vim-mode), leaves insert or visual mode instead |
| ↑, ↓ | The completion list | Moves through the suggestions |
| ↵, Tab | The completion list | Accepts the suggestion |
| Esc | The completion list | Closes it |
| Tab, ⇧Tab | A [snippet](customising.md#snippets)'s fields | Moves to the next or the previous field |
| Esc | A snippet's fields | Leaves them |
| ↵, ⇧↵ | The [find bar](files-parameters.md#find-and-replace) | Finds the next or the previous match |
| Esc | The find bar | Closes it |
| ←, →, ↑, ↓ | The grid | Selects the next cell that way |
| ⇧ with an arrow | The grid | Extends the selection by a cell that way |
| ⌘ with an arrow | The grid | Selects the first or last cell of the row, or of the column's loaded rows |
| ⇧⌘ with an arrow | The grid | Extends the selection to the edge |
| Page Up, Page Down | The grid | Selects the cell a screenful of rows up or down |
| ↵ | Editing a grid cell | Keeps the value |
| Esc | Editing a grid cell | Cancels the edit |
| ↵ | The grid's filter, with **In the database** on | Runs the statement again with the filter |
| ↵ | The hex viewer's offset field | Goes to the offset |
| ↵ | Search data's value field | Searches |
| ↵ | **Parameter values** | Runs the statement |
| ↵ | A password prompt, or the name of a project, a new query or a report | Connects, creates or renames, as the dialog's main button does |
| Esc | Any dialog | Closes it without doing anything |
| Tab, ⇧Tab | A dialog | Moves between its fields and buttons |
| Space, ↵ | A button that has focus | Presses it |
| ↑, ↓ | [Quick open](explorer.md#quick-open) | Moves through the list |
| ↵ | Quick open | Opens the row, as its footer says |
| ⌥↵ | Quick open | Opens a file in the pane beside, a table's data, or a new console on a data source |
| ⇧↵ | Quick open | Shows a table's, view's or function's definition |
| Esc | Quick open | Closes it |
