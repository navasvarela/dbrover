# Settings

**View → Settings…** (**DbRover → Settings…**, ⌘, on a Mac) opens the settings in a tab beside
your consoles. Asking again brings the same tab to the front; close it like any other tab.
Everything DbRover lets you set is in this one tab.

![Settings, on the Editor page](images/settings.png)

The sidebar lists its pages:

- **Appearance**: the theme, matching the system or always light or dark, as **View → Theme**
  chooses it.
- **Editor**: [Vim mode](consoles.md#vim-mode) and its use of the system clipboard, relative
  line numbers, how [Format SQL](consoles.md) writes keywords and indents, and which
  [problems](consoles.md) the console points out while you type.
- **Grid**: how much of each binary value, such as an image or a blob, a result's cell keeps,
  and how much of a longer one the value panel reads again by its row's key. A longer value's
  cell says what it is and how big, `<PNG image, 2.3 MB>`.
- **Value panel**: what the value panel's map draws behind geographic shapes: nothing, as by
  default, OpenStreetMap, or a tile server of your own. Any of them fetches tiles for the area
  on screen, so the server learns which part of the world you look at.
- **Query history**: how long [the history](history.md) keeps statements, and how many it keeps
  for each data source.
- **Server activity**: how often a new [Server activity](server-activity.md) tab reads its
  server, or that it starts paused.
- **Data search**: how long [Search data](data-search.md#limits) spends on each table, how many
  of its rows it shows, and whether it searches views.
- **Dumps**: the path of each program [Dump and restore](dump-restore.md#finding-the-programs)
  runs, where you don't want the one DbRover finds. A path typed here is trusted to run.
- **Reports**: the limits every [report](reports.md#limits) runs under unless its file sets its
  own, where runs keep their work folders, whether a long run keeps the computer awake, and how
  many runs of each report are kept.
- **MCP**: what [AI assistants](mcp.md) may do in a project that doesn't say otherwise.
- **Updates**: whether DbRover checks for a new release when it starts.
- **Files**: the folder DbRover keeps your settings in and where that choice came from, with
  **Choose…** to keep them elsewhere and **Use the default folder** to go back (see
  [Choosing the settings folder](files.md#choosing-the-settings-folder)). It also says whether
  the folder is in a Git repository, and offers **Add a .gitignore** when it has none (see
  [Keeping your settings in Git](files.md#keeping-your-settings-in-git)).
- **Keymap**: every action's keys, from `keymap.toml` (see [Keyboard shortcuts](shortcuts.md)).
- **Custom actions**: the actions in `actions.toml` (see
  [Actions, snippets and themes](customising.md)).
- **Exports**: your own export formats in `exports.toml` (see
  [Your own export formats](export-formats.md)).

Under **Projects**, each of your [projects](explorer.md) has a page of its own, with whether, and
how, [AI assistants](mcp.md) may use it. Right-click a project in the explorer and choose
**Project settings…** to open its page.

Type in **Search settings** to find anything on these pages by a word it shows, or one it is
known by: *dark*, *indent*, *timeout*, *format*. A search lists settings, shortcuts, custom
actions, export formats and projects together, and the sidebar counts what each page has that
matches. A custom action, an export format or a project found by a search has **Open**, which
shows its page; click a page
in the sidebar to leave the search.

## Where each page saves

- **Appearance, Editor, Grid, Value panel, Query history, Server activity, Data search, Dumps, Reports and Updates** save every
  change at once in `settings.toml` (see [Where DbRover keeps its files](files.md)), except the
  theme, which is kept with the window's layout. After editing `settings.toml` by hand, click **Reload** at the
  bottom of the page.
- **MCP** and **a project's page** also save every change at once, in `projects.toml`. On a
  project's page, a setting the project changes has **Reset** beside it, which goes back to the
  default from the MCP page; the others say *Default*. A list of schemas is saved when you
  leave its field or pick **Only**. MCP servers already running keep what they started with.
- **Files** changes nothing until you confirm a new folder with **Restart DbRover**; DbRover
  writes the choice as it quits, in the data folder. **Add a .gitignore** is the exception: it
  writes the file at once. While `--config-dir` or `DBROVER_CONFIG_DIR` chooses the folder,
  **Choose…** and **Use the default folder** are greyed out.
- **Keymap**, **Custom actions** and **Exports** show what their files hold; you change them by
  editing `keymap.toml`, `actions.toml` and `exports.toml`. At the top of each page are the
  file's name (hover over it for its full path), **Reload**, to read it again after editing it,
  and **Create keymap.toml**, **Create actions.toml** or **Create exports.toml**, which writes a
  commented starting file (an existing one is kept). What a file got wrong is listed under them.

**View → Keymap…**, **View → Custom actions…** and **View → Exports…** open those pages
directly, and so does the status bar's link when one of their files has problems.
