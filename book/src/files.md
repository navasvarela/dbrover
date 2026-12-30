# Where DbRover keeps its files

DbRover keeps your settings in one folder and this machine's own files in another, the same
two on every platform:

| Platform | Settings folder | Data folder |
| --- | --- | --- |
| macOS | `~/.config/dbrover/` | `~/.local/share/dbrover/` |
| Linux | `~/.config/dbrover/` | `~/.local/share/dbrover/` |
| Windows | `%USERPROFILE%\.config\dbrover\` | `%USERPROFILE%\.local\share\dbrover\` |

On Linux, `$XDG_CONFIG_HOME` and `$XDG_DATA_HOME` move them, as for other programs. The
settings folder can also be one you choose; see [Choosing the settings folder](#choosing-the-settings-folder).

| File | What it holds |
| --- | --- |
| `data_sources.toml` (settings folder) | Your data sources. No passwords. |
| `projects.toml` (settings folder) | Your projects. Which project a data source is in is written in `data_sources.toml`. |
| `consoles/<data source id>/*.sql` (settings folder) | Your query consoles, one file each. See [Query consoles](consoles.md#consoles-are-saved). |
| `diagrams/<project>/*.toml` (settings folder) | Your ER diagrams, one file each, in a folder per project (`_none` for data sources in no project). See [ER diagrams](diagrams.md#diagrams-are-saved). |
| `history.sqlite` (settings folder) | Every statement DbRover and MCP clients sent, with its time, duration, outcome and where it came from (see [The query history](history.md)), and each report's last runs (see [Runs](reports.md#runs)). |
| `keymap.toml` (settings folder) | Your shortcuts, if you changed any. See [Keyboard shortcuts](shortcuts.md#changing-them). |
| `settings.toml` (settings folder) | Your choices in **View → Settings…**, such as how SQL is formatted and whether to check for updates, and the explorer's [query folders](explorer.md#query-folders). |
| `actions.toml`, `snippets.toml`, `theme.toml` (settings folder) | Your own actions, snippets and colours, if you wrote any. See [Actions, snippets and themes](customising.md). |
| `exports.toml` (settings folder) | Your own export formats, if you wrote any. See [Your own export formats](export-formats.md). |
| `reports/*.toml` (settings folder) | Your reports, one file each, for every project. See [Reports](reports.md). |
| `.gitignore` (settings folder) | Keeps `history.sqlite` out of Git commits. Written once, when DbRover creates the folder or you choose one in **Settings › Files**, and never replaced. See [Keeping your settings in Git](#keeping-your-settings-in-git). |
| `trusted_commands.toml` (data folder) | The command actions, password commands and export programs you chose **Run** for, each as it was then. See [Commands](customising.md#the-first-run), [Password from a command](data-sources.md#password-from-a-command) and [Programs](export-formats.md#programs). |
| `accepted_settings.toml` (data folder) | Each data source's settings as you last accepted them on this computer. DbRover asks before connecting with others. No passwords. See [When settings change outside DbRover](data-sources.md#when-settings-change-outside-dbrover). Also how strict you left each [safety level](data-sources.md#safety-levels) and each project's [MCP permissions](mcp.md#when-permissions-change-outside-dbrover). |
| `report-runs/` (data folder) | Each running report's DuckDB file and what it spills, in a folder per run, removed when the run ends, or kept for a week when a run that stopped can resume; unless **Settings › Reports** picks another **Work folder**. See [Memory and disk](reports.md#memory-and-disk). |
| `settings_folder.toml` (data folder) | The settings folder you chose in **Settings › Files**, if you chose one. |
| `app.ron` (data folder) | The window's size and position, the panel layout, the theme you picked, the recent `.sql` files and which file each console tab shows. |
| `logs/dbrover.YYYY-MM-DD.log` (data folder) | One log file per day. The last seven are kept. |
| `logs/dbrover-mcp.YYYY-MM-DD.log` (data folder) | The same for `dbrover mcp`, the server AI assistants use. |
| `logs/dbrover-report.YYYY-MM-DD.log` (data folder) | The same for `dbrover report run`, which runs a report from the command line (see [From the command line](reports.md#from-the-command-line)). |

Passwords are not in any of these files: they are in your system's keychain, under the service
name `dbrover`. See [Data sources](data-sources.md#passwords-and-the-keychain).

The settings folder holds what you would want on another machine, and nothing that trusts
anything: a command in `actions.toml` or `exports.toml`, or a password command in `data_sources.toml`, still asks
before its first run on each machine, because what you trusted is in the data folder. So is where
you agreed each data source may connect: one that a pull or a sync changed asks before it is used.

Up to version 0.20, DbRover kept its files in the platform's own folders:
`~/Library/Application Support/dbrover/` on macOS, and `%APPDATA%\dbrover\` on Windows. The
first start of a newer version copies them into the folders above and says where they came
from; the old folder is left as it was, with a note in it.

SSH tunnels share `~/.ssh/known_hosts` with `ssh`: DbRover reads it to check SSH servers' host
keys, and adds a line when you trust a new one. See
[SSH tunnels](data-sources.md#ssh-tunnels).

## data_sources.toml

You can edit this file by hand, or change it with `git pull`, while DbRover runs. DbRover
reads it again when its window comes back to the front, and again just before each save or
delete, which then changes only the data source you saved or deleted: data sources added or
changed in the file meanwhile are kept, and the explorer shows them. A save changes only the
lines of the data source it saves: your comments, blank lines and the order you chose stay, and
a new data source goes at the end.

```toml
[[data_source]]
id = "6f1c0d9e-3b8a-4c3e-9f57-2d1e8a7b5c40"
name = "local"
color = "teal"
project = "5b0c7d1e-2f3a-4b5c-8d6e-7f8091a2b3c4"
driver = "postgres"
host = "localhost"
port = 5432
database = "app"
user = "juan"

[[data_source]]
id = "b3c9e1f2-7a4d-4b8e-9c2f-1d5e6a7b8c90"
name = "production"
color = "red"
driver = "postgres"
host = "db.example.com"
port = 5432
database = "app"
user = "juan"

[data_source.tls]
mode = "verify-full"
ca_file = "/Users/juan/certs/example-ca.pem"

[[data_source]]
id = "0b6a4f8e-91d2-4e7a-a1c3-5f0e2d9b7c18"
name = "chinook.db"
driver = "sqlite"
path = "/Users/juan/data/chinook.db"
read_only = true
```

- `id` identifies the data source for good, including its keychain entry. Don't change it; for
  a new data source by hand, any unique UUID will do.
- `color` is optional: `red`, `orange`, `yellow`, `green`, `teal`, `blue`, `violet` or `pink`.
- `project` is optional: the `id` of a project in `projects.toml`. Left out, or naming a project
  that doesn't exist, the data source is in **No project**.
- `mcp_login` is optional, for network engines: `mcp_login = { user = "assistant" }` is the
  user AI assistants sign in as (see [The MCP login](mcp.md#the-mcp-login)). Its password is
  in the keychain.
- `tls` is optional for every server engine: `mode` is `disable`, `prefer`, `require` or
  `verify-full`, and `ca_file` is only read with `verify-full`. Left out, it is `prefer`, which
  falls back to an unencrypted connection. The
  engines that serve TLS on a port of its own (ClickHouse, Redis, MongoDB, Elasticsearch,
  Cassandra and Trino) don't offer `prefer` in their dialog, which starts at `disable`.
- `read_only` is optional and defaults to `false`. It opens a SQLite or DuckDB file read-only; `safety`
  is the setting for every engine.
- `safety` is optional: `normal` (the default, left out), `careful` or `read-only`. See
  [Safety levels](data-sources.md#safety-levels).
- `host`, `port`, `database`, `user`, `path` and `ca_file` may hold `${NAME}` placeholders,
  resolved from the environment when connecting (see
  [Placeholders](data-sources.md#placeholders-variable)). A port with one is a string:
  `port = "${PGPORT}"`.

An export (**File › Export data sources…**) is the same `[[data_source]]` tables, with a
`format_version = 1` line and the projects as `[[project]]` tables, as `projects.toml` writes
them. See [Moving data sources to another machine](sharing.md).

If the file can't be read at start-up — say, a typo while editing it — the explorer shows the
error and DbRover refuses to save or delete anything, so it never overwrites your file with an
empty list. Fix the file, then switch back to DbRover. A file that stops being readable while
DbRover runs, such as one left with a merge's conflict markers, is never written over either:
the log console says why, saves fail until it is fixed, and the explorer keeps the data sources
it had.

## projects.toml

Like `data_sources.toml`, DbRover reads it again when its window comes back to the front and
before each save, which changes only the lines of the project or setting you saved, keeping
your comments and order.

```toml
[mcp_defaults]
read = true
write = false
schema = false
admin = false
max_rows = 500
statement_timeout = "30s"
schemas = "all"

[[project]]
id = "5b0c7d1e-2f3a-4b5c-8d6e-7f8091a2b3c4"
name = "Web shop"
slug = "web-shop"
mcp_enabled = true

[project.mcp]
write = true
schemas = ["public"]
```

- `id` is what data sources point at. Don't change it.
- `slug` is lower-case letters, digits and single hyphens, and must be unique. It is kept when
  the project is renamed.
- `mcp_enabled` lets AI assistants use the project's databases through `dbrover mcp`; see
  [Connecting an AI assistant](mcp.md). A new project starts with it `false`.
- `mcp_defaults` sets what MCP clients may do in every project, and a `[project.mcp]` table
  under a project overrides it for that project. `read`, `write`, `schema` and `admin` are the
  [permissions](mcp.md#permissions); `max_rows` and `statement_timeout` (such as `"30s"` or
  `"2m"`) limit each call; `schemas` is `"all"` or a list such as `["public", "reports"]`.
  Project settings and View › Settings › MCP edit all of these.

Unknown keys are refused rather than ignored, so a setting that is misspelt, or one written by a
newer DbRover, never goes unnoticed. If the file can't be read, the explorer lists every data
source ungrouped and DbRover refuses to change projects until the file is fixed, so it never
overwrites it.

## Choosing the settings folder

To keep your settings somewhere else, such as a folder that a service syncs between your
machines or a repository of your dotfiles, open **View → Settings…**, then **Files**, and click
**Choose…**:

- **A folder with DbRover's settings in it**, from another machine or an earlier choice, is
  used as it is. Nothing is copied into it, and the folder you used before stays as it was.
- **An empty folder** gets a copy of your settings, or none if you pick **Start with no
  settings**.
- **Any other folder**, one with other files in it, isn't used: choose an empty folder inside it.

Click **Restart DbRover**. DbRover quits as usual, asking about unsaved consoles and open
transactions first, and starts again on the new folder, copying your settings into it first
if you asked for that. **Use the default folder** goes back the same way.

![Settings › Files, with the settings kept in a folder chosen there](images/settings-files.png)

The choice is kept in the data folder, so it belongs to this machine: on another machine,
choose the same synced folder there too. Passwords stay in that machine's keychain, so each
data source asks for its password once on a new machine. Two folders that share data sources
(one copied from the other) share their passwords too: deleting a data source in one forgets
its password for both.

If the folder isn't there when DbRover starts (a drive that isn't connected, a synced folder
that was moved), DbRover uses the default folder for that session and says so. Your choice is
kept, so the folder is used again once it is back.

DbRover puts a `.gitignore` in a settings folder it creates, or one you choose here, unless
there is one already, so a folder kept in Git doesn't commit the query history
(`history.sqlite`, which holds the text of every statement). **Files** says whether the folder
is in a Git repository and, if it has no `.gitignore`, offers **Add a .gitignore**. DbRover
never changes a `.gitignore` that is there, and doesn't write it again if you delete it.

**Using one folder on two machines:** quit DbRover on one before using the other. Each file is
written whole, but a sync service can't merge two machines' changes to the same file, and it
may copy `history.sqlite` while DbRover is writing to it.

### For one start only

`--config-dir <folder>` on the command line, or the `DBROVER_CONFIG_DIR` environment variable,
sets the settings folder for that start, over the choice in Settings, for example to keep a
second set of data sources apart:

```bash
dbrover --config-dir ~/work/dbrover
```

The folder must be an absolute path or start with `~`. It is created if it isn't there.
**Settings › Files** shows the folder, and can't change it while the flag or variable is set.
`dbrover mcp` takes the same flag and variable; see
[Connecting an AI assistant](mcp.md#another-settings-folder).

## Keeping your settings in Git

The settings folder is plain files, so it can live in a Git repository: your dotfiles, or a
team's repository of queries and reports. DbRover has no Git of its own; you commit, pull and
push as you would any files, and DbRover keeps out of Git's way.

**What to commit.** Everything DbRover writes there but the history: `data_sources.toml`,
`projects.toml`, `settings.toml`, `reports/`, `diagrams/`, and the files you write yourself
(`keymap.toml`, `actions.toml`, `snippets.toml`, `theme.toml`, `exports.toml`). Consoles in
`consoles/` are saved a second after you stop typing, so every pause is a change; commit them
if you want them on another machine, or uncomment `consoles/` in the `.gitignore`.

**What stays out.** `history.sqlite` holds the text of every statement you ran and the old
values of the cells you edited, changes with each statement, and is this machine's. The
`.gitignore` DbRover writes into a folder it creates leaves it out, with the `-wal` and `-shm`
files SQLite keeps beside it:

```gitignore
# Written by DbRover. The query history is this machine's, holds the text of every
# statement, and changes with each one; don't commit it.
history.sqlite
history.sqlite-*
# Consoles are saved as you type. Uncomment to keep them out of commits too.
# consoles/
```

DbRover writes it when it creates the settings folder, or into a folder you choose in
**Settings › Files**, and only if there is no `.gitignore` there. It never changes one that
is there, and doesn't write it again if you delete it. **Settings › Files** says whether the
folder is in a Git repository and, while it has no `.gitignore`, offers **Add a .gitignore**.

**What never reaches the repository.** Passwords are in each machine's keychain, and the
commands you trusted to run (command actions, password commands, export programs) are trusted
in each machine's data folder. A settings folder cloned onto another machine, or pulled with
someone else's changes, asks for each password once there and asks before running any command
for the first time. A pull that changes where a data source connects shows you the change
[before it connects](data-sources.md#when-settings-change-outside-dbrover).

**Pulling while DbRover runs.** DbRover reads the folder's files again when its window comes
back to the front, and again just before it saves one, so a `git pull` in a terminal is never
undone by DbRover's next save:

- A data source or project added, changed or removed by the pull shows in the explorer once
  you switch back to DbRover. Saving one of yours changes only that one's lines in the file,
  keeping the others, your comments and their order, so `git diff` shows only your change.
- `settings.toml`, a console and a diagram follow the pulled file if you had nothing unsaved
  in them. If you had, or if a save of yours finds the file changed, they say so and offer
  **Reload** (take the file's) or **Keep mine** (write yours over it).
- A file a merge left with conflict markers can't be read, so DbRover never writes over it:
  the log console or the page says why, and saving waits until you fix the file.

**A team's repository.** One repository can hold what a team shares, each person pointing
DbRover at the parts they use:

| In the repository | In DbRover |
| --- | --- |
| `queries/*.sql` | **File › Add query folder…**, so the explorer lists them; see [Query folders](explorer.md#query-folders). |
| `reports/*.toml` | `dbrover report run ./reports/<name>.toml` from the checkout, or the files copied into the settings folder's `reports/` for the app's **Reports**. |
| An export of the team's data sources | **File › Import data sources…** on each machine, again after a pull that changed it; see [Moving data sources to another machine](sharing.md). |

A CI job can run a report straight from the checkout, against a settings folder of its own that
has the data sources the report reads, and keep what it wrote and what it said:

```bash
dbrover report run ./reports/trial-balance.toml --config-dir ci-settings \
  -p month=2026-10 -o out/ --json > out/run.jsonl
```

Each run of a report names the version of its file that ran, as Git calls it (the file's
*blob id*). The report's [Runs](reports.md#runs) show it, the command line prints it, and
`git log --find-object=<id>` lists the commits that had exactly that file, so you can tell
which version of a report wrote a given set of files.

## Starting over

To reset the layout, use **View → Reset layout**. To go back to the default shortcuts, delete
`keymap.toml` and click **Reload** in **View → Keymap…**; for the default settings, delete
`settings.toml` and click **Reload** in **View → Settings…**. To forget everything, quit DbRover and
delete its folders; the passwords stay in the keychain until you delete the `dbrover` entries
there too.
