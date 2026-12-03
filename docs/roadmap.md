# Roadmap

Each milestone ends with something usable and a short demo note in this file. Milestones are
sized for evenings-and-weekends pace; the order matters more than the dates.

## M0 — Foundations

- Cargo workspace with the crates from [Architecture](architecture.md), mostly empty.
- CI (fmt, clippy `-D warnings`, test).
- `eframe` window with an `egui_dock` layout: explorer (left), console tabs (centre),
  log console (bottom). Layout persisted.
- `tracing` → log console pipeline working with app events.
- Engine runtime started, `Command`/`Event` channels wired, repaint on event.

**Exit:** the app opens, shows three panels, logs "engine started" in the log console.

**Demo note:** done. `cargo run -p dbrover-app` opens the docked layout, and the status bar shows
"Engine running". The log console shows "engine started" with level/search filters, and the
same entries go to `logs/dbrover.<date>.log`. The layout survives restarts; **View → Reset layout**
restores the default. An egui_kittest test drives the whole app headlessly.

## M1 — Data sources and sessions

- New / edit / delete data source dialog for Postgres and SQLite.
- `data_sources.toml` read/write, passwords in keychain.
- Connect, disconnect, test connection; status dot in the tree.
- Connection lifecycle in the log console.
- Driver conformance suite started (connect, simple query).

**Exit:** I can add my local Postgres and a SQLite file, connect to both, and see it logged.

**Demo note:** done. In the explorer, **+** opens the data source dialog for PostgreSQL or
SQLite, with **Test connection**. Data sources are saved to `data_sources.toml` and passwords to
the OS keychain. Double-click (or the context menu) connects and disconnects. The status dot
shows disconnected / connecting / connected / failed, and the tooltip shows the server version
or the error. Connection lifecycle and timings appear in the log console. Covered by driver
conformance tests against a real Postgres 17 and SQLite, headless engine tests, and a UI test
that adds a SQLite data source through the dialog.

Follow-ups left out of M1:

- ~~TLS for Postgres (`sslmode`).~~ Done in DB0: `disable`, `prefer`, `require` and
  `verify-full` with an optional CA file, on rustls.
- ~~A file picker for SQLite paths.~~ Done: **Browse…** and **New…** (create an empty database).
- ~~Prompting for a password when none is saved or the keychain is unavailable.~~ Done in W1.
- Noticing when an established connection drops (the session still shows "connected").
- Duplicate data source; ~~colour and safety level per data source~~ (colour in M4, safety
  levels in W2).
- Preserving comments in `data_sources.toml` (`toml_edit`).

## M2 — Connection explorer

- Lazy catalog tree down to columns, indexes, constraints for both drivers.
- Refresh subtree, filter loaded nodes, hide system schemas.
- Show definition for views and functions.

**Exit:** I can browse a real work schema without waiting on the UI.

**Demo note:** done. Expanding a data source connects it and loads the tree one level at a time,
with a spinner per loading node. PostgreSQL shows databases (others open their own connection
on demand), schemas, tables, views, materialized views, functions and sequences, then columns,
indexes, constraints and triggers per table. SQLite shows schemas, tables and views, then
columns, indexes, foreign keys and triggers. The filter box matches loaded nodes, the
**System** checkbox shows system schemas and tables, Refresh reloads a subtree, and Show
definition opens the source in a read-only window. Covered by a catalog walk over a fixture with
every object kind on both drivers, an engine test that connects on first expand, and a UI test
that clicks down to a table's columns.

Follow-ups left out of M2:

- `CREATE TABLE` DDL for Postgres tables (no `pg_get_tabledef`; see the explorer doc's open
  questions).
- Counts on folders, and row estimates on tables.
- Keyboard navigation and selection in the tree.
- A per-data-source "show system objects" setting (it is global now).
- Detecting dropped connections (still from M1; built in W3).

## M3 — SQL runner

- Query console tabs with highlighting and statement-under-cursor.
- Run statement / selection / script, with `dbrover-sql` splitting.
- Streaming result grid with paging and `FetchMore`.
- Cancellation for both drivers.
- Errors with position underline; Postgres notices in the log console.
- Safety confirmations for `UPDATE`/`DELETE` without `WHERE`.

**Exit:** I use DbRover instead of `psql` for a day of ordinary queries.

**Demo note:** built; the exit criterion (a day of real use) is still to be tried. Right-click a
data source → **New query console**, or a table → **Open data**. Each console has its own
connection:
- **Editing:** SQL is highlighted by `dbrover-sql`'s lexer.
- **Running:** ⌘↵ runs the selection or the statement at the cursor; ⇧⌘↵ runs everything,
  stopping at the first failure. ⌘. cancels on both drivers.
- **Results:** the grid shows 500 rows; **Load more rows** or scrolling to the bottom loads the
  next 500.
- **Errors:** the error's position is underlined in the editor.
- **Safety:** `UPDATE`/`DELETE` without `WHERE` asks "Run anyway?".
- **Notices:** PostgreSQL notices appear in the log console.

Covered by:
- Driver checks for execution (paging, NULL, abandoning a result, error positions) and
  cancellation on PostgreSQL 17 and SQLite.
- Headless console engine tests (scripts, paging, failures, cancel, a new run discarding unread
  rows).
- Console state tests, and a UI test that opens a table's data and loads the next page.

Writing that UI test found a real bug: "Load more rows" was drawn below a grid that takes all
the space, so it couldn't be clicked; it now sits in the summary line. A stress run found a
cancel race that left endless SQLite queries running; see "Hard-learned" in the SQL runner doc.

Follow-ups left out of M3 (most belong to M4 anyway):

- Explain (⌥⌘E), manual transactions, persisted consoles, query history, export.
- Cell selection and copying ranges, a cell viewer, client-side sort and filter.
- Line numbers, current-statement highlight, completion.
- Per-data-source safety levels (confirm any change on production).
- Positions for SQLite's "no such table/column" errors (SQLite doesn't report them).

## M4 — Daily-driver polish

- Console files persisted; reopen where I left off.
- Query history with search.
- Manual transaction mode.
- Copy as TSV, export CSV/JSON.
- `EXPLAIN` action.

**Exit:** I use DbRover instead of my usual database tool for a week, and keep a list of what I
missed.

**Demo note:** built; the exit criterion (a week of real use) is still to be tried.
- **Consoles are files:** each console is `consoles/<data-source-id>/console.sql` (then
  `console_2.sql`, …), saved a second after typing stops and on quit. Quit with consoles open
  and they come back with their text. Closed consoles you typed in are under the data source's
  **Open saved console** menu.
- **History:** **History** in a console searches every statement run on its data source, with
  time, outcome, duration and rows; **Insert** puts one back at the cursor.
- **Transactions:** switch a console to **Manual commit**, run an `INSERT`, and the toolbar
  shows "● Transaction open" until **Commit** or **Rollback**. Closing the console,
  disconnecting or quitting first asks whether to roll it back.
- **Explain:** ⌥⌘E (or **Explain**) shows the plan of the statement at the cursor.
- **Grid:** click, shift-click or drag to select cells, ⌘C copies them as TSV; click a header to
  sort and type to filter the loaded rows (labelled as such); double-click or Space opens a
  cell in a viewer that pretty-prints JSON; **Export → CSV…/JSON…** saves the rows as shown.
- **Editor:** line numbers, and the statement ⌘↵ would run is shaded.

Covered by:
- Store tests for console files, the history (ordering, `LIKE` escaping) and CSV/JSON export.
- A driver check for transaction status on PostgreSQL 17 and SQLite.
- Headless engine tests: console files across a restart, history records and search, manual
  mode with rollback, a user's own `BEGIN` and disconnecting, committing a failed PostgreSQL
  transaction, and exports.
- Console and grid state tests (sorting, filtering, selection, TSV, statement insertion,
  Explain error positions), and UI tests that restore a console from its file and save an
  edit, insert from the history, roll back in manual mode and confirm closing, explain, and
  sort, view and export rows.

Writing those UI tests found two older layout bugs: the default layout gave the explorer 80% of
the width (egui_dock's split fraction is the first node's share), and in a short console the
resizable results panel drew its contents under the editor, which took their clicks. Editor
and results are now split by hand.

Follow-ups left out of M4:

- Renaming consoles, and deleting saved ones from the UI.
- Pruning old history entries; searching all data sources at once.
- "Commit and close" in the rollback warning.
- Sorting and filtering in the database (re-running the query with `ORDER BY`/`WHERE`).
- Copying a selection with its column headers; exporting all rows, not only loaded ones.
- A visual check of the editor gutter and grid under the new theme (UI tests can't see paint).

## M5 — Personalisation

Picked after M4, in this order, one PR each: `keymap.toml`, autocompletion from the cached
catalog, editing data in the grid.

**Keymap demo note:** built. **View → Keymap…** lists every action with its id and shortcut;
**Create keymap.toml** writes a file with every default commented out, and **Reload** applies
edits. A typo in the file is listed as a problem (and counted in the status bar) instead of
discarding the rest. Covered by store and engine tests for reading, creating and reloading the
file, parser and conflict tests, and a UI test that runs a statement with a rebound key.

**Completion demo note:** built. Typing in a console suggests columns of the tables the
statement names, tables, schemas and keywords from the explorer's cached catalog, loading
what's missing in the background; ⌃Space asks anywhere, `alias.` lists that table's columns.
Covered by tests for finding the prefix, qualifier and table references, ranking candidates,
reading and requesting catalog levels, accepting a candidate, and a UI test that completes a
column on a fresh connection.

**Grid editing demo note:** built. Open a table's data, double-click a cell (or F2), type, and
**Submit** writes one `UPDATE` per changed row, all or none; in manual commit mode they join
the open transaction. Results that aren't one table's rows, or lack its primary key, say
"Read-only" and why. Covered by a `describe_table` conformance check on both drivers, engine
tests for all-or-none edits in a transaction or a savepoint (SQLite and PostgreSQL), tests for
deciding what's editable and generating `UPDATE`s, and a UI test that edits and submits a
cell.

The original candidates:

- `keymap.toml`, themes, fonts.
- Custom catalog actions (`actions.toml`) and snippets.
- Autocompletion from the cached catalog.
- SSH tunnels (`russh`; built in W3).
- Editing data in the grid.
- MySQL driver; a driver for the `db-data-structures` engine.

## SQL tools

Three additions to the query console, one PR each: a formatter, a syntax checker and linter,
and context-aware completion.

**Formatter demo note:** built. Type `select id,name from users where active=true` and press
⌥⌘L (or **Format**, or **Code → Format**): the statement is laid out clause by clause with
upper-case keywords and the cursor stays on its token; ⌘Z takes it back in one step. ⇧⌥⌘L
formats the whole console. **View → Settings…** switches keywords to lower case or as typed,
and the indent width, saved in `settings.toml`. The formatter is our own, over the lexer,
because `sqlformat` changed string literals and dollar-quoted bodies (see the SQL runner doc).
Covered by a corpus of PostgreSQL and SQLite statements formatted in every setting, whose
tokens must come out identical (ignoring whitespace and keyword case) and stable when formatted
twice; layout, cursor-mapping and safety-check tests; settings file and engine tests; and a UI
test that formats with ⌥⌘L, undoes it, and formats again from the Code menu after switching to
lower case.

**Linter demo note:** built. Type `select * from orders where id = null;` and, once typing
pauses, `= null` gets an amber wave; hover for "= NULL is never true; use IS NULL". An
unfinished `select id from orders where` gets a red one, and the toolbar says
**1 error, 1 warning**; F8 jumps between them. Run something so the console connects, and its
statements are also prepared (never run) on its own connection: a misspelt column then shows
the database's own message. Rules are switched off in View → Settings…. Syntax errors come
from `sqlparser`, only for data queries and changes, with a list of constructs it wrongly
rejects found by a corpus of valid statements. Covered by that corpus and lint tests in
`dbrover-sql`, a `validate` conformance check on both drivers, engine tests that validation
never connects, never disturbs unread rows and skips open PostgreSQL transactions, problem
and catalog-lint tests, and a UI test that hovers a warning and an error.

**Completion demo note:** built, extending M5's completion. `SELECT * FROM cus` offers the
`customers` table, not columns; `JOIN customers c ON c.` lists its columns with their types;
`INSERT INTO orders (cu` offers only `orders`' columns; `WITH big AS (SELECT id AS big_id
FROM orders) SELECT * FROM big WHERE big_` offers `big_id`, read from the CTE by the parser
(the lexer when it doesn't parse); `coal` gives `coalesce()` with the cursor inside. `cid`
fuzzy-matches `customer_id`, and what you accepted lately rises to the top in every console.
The list has the explorer's icons and each candidate's type. Covered by context, derived
table, ranking, function and projection tests, and a UI test that completes a table after
`FROM` (where the column of the same prefix isn't offered) and an alias's column after its
dot. Fixed on the way: the list never grew past the height of its first frame.

## Release track

Downloads that install like any other desktop app, instead of building from source. The full
plan, including the decisions it needs first, is in [Releasing](releasing.md).

- **R1 — First downloadable build:** unsigned macOS (universal `.dmg`) and Linux (AppImage,
  `.deb`) builds attached to a draft GitHub release by a tag-triggered workflow; Windows in CI,
  its installer attached once tried on a real machine. Also `--version`, the MIT OR Apache-2.0
  licence files, and the Install chapter rewritten.
- **R2 — Trusted installs:** macOS signing and notarization, Windows signing, a Homebrew cask,
  generated release notes.
- **R3 — Updates:** an in-app update notice, then installing updates from the app (macOS and
  the AppImage), with signed packages and a `latest.json` on each release.
- **R4 — Windows parity:** Windows copies update themselves like the others, the installer is
  signed with the update key and listed in `latest.json`, and the website and manual offer the
  installer. Authenticode signing follows the app's rename. Layers, decisions,
  risks and exit: [R4](releasing.md#r4--windows-parity).

**R4 demo note:** built; the update itself is still to be tried on a Windows machine with the
next release. On Windows, a copy installed with the installer (one with `uninstall.exe` beside
`dbrover.exe`) that is older than the newest release says "DbRover 0.13.0 is available" in the
status bar. **Install and restart** shows the download's progress, then "DbRover 0.13.0 is
downloaded" and **Restart now**. With a transaction open in a manual-commit console, **Restart
now** asks first; once DbRover has quit, the installer's progress bar appears and the new version
starts. A portable copy instead says it wasn't installed with DbRover's installer and offers
**Open release page**. Releases sign the installer with the update key and list it as
`windows-x86_64` in `latest.json`. Authenticode signing comes after the app's rename; the choice
of service is an open decision in
[Signing the Windows installer](releasing.md#signing-the-windows-installer). dbrover.org's
download button says **Download for Windows** to Windows visitors and links the installer, the
download section has an **Installer** button, and the manual's Install chapter walks through
the first-run SmartScreen block (**More info › Run anyway**), as seen when v0.12.0's installer
was tried on a real Windows machine, and the Windows update. Covered by unit tests of
keeping the installer (one file, replaced by the next), of its passive `/P /R` command line, and
of telling an installed copy from a portable one; the update state and dialog tests with a kept
installer; the engine and UI tests of the install flow with a fake installer; and, by hand on a
Mac, the workflow's signature, manifest and `cargo-packager-updater`'s check of a Windows
entry (see [R4's status](releasing.md#r4--windows-parity)).

**Update notice demo note:** built, ahead of R2. Start a build older than the newest release,
and the status bar says "DbRover 0.2.0 is available"; click it for the version you have and
**Open release page**. **Help › Check for updates…** asks on demand and says "You're up to
date" otherwise. The check at start-up can be switched off in **View → Settings…**
(`[updates] check_on_start` in `settings.toml`); a failed automatic check is only logged. The
engine asks GitHub's `releases/latest` through a `ReleaseFeed` trait, so tests use a fixed feed
and never the network. Covered by version comparison and state tests, an engine test of both
answers, a dialog test, and a UI test that finds a newer release at start-up and an up-to-date
one on request.

**Renaming to DbRover:** another database client called DBDesk came first, so dbdesk becomes
**DbRover** (`dbrover` for the command, crates and packages) in 0.13.0, with the site at
dbrover.org and dbdesk.org redirecting to it. In layers: the plan; the migration, which copies
the previous install's settings, consoles, history and custom files once on the first start and
moves saved passwords to the new credential-store name on first use; the mechanical rename;
the site; and the manual and README. On macOS and the AppImage, copies of 0.12.0 and earlier
update to DbRover from the app, through GitHub's redirect from the old repository. Names,
migration, updates, the domain steps and the maintainer's steps:
[Renaming to DbRover](releasing.md#renaming-to-dbrover).

**Rename demo note:** built, waiting for the repository rename and 0.13.0. Start DbRover on a
machine where dbdesk ran: a window says your data was copied from dbdesk's folder, and the
explorer shows the same data sources, projects and consoles, the history has every statement,
and `actions.toml`, `snippets.toml`, `theme.toml` and the keymap apply. dbdesk's folder is left
as it was, with `copied-to-dbrover.txt` in it. Connecting to a data source with a saved
password finds it under the old keychain name and moves it to `dbrover`. If the copy fails,
the window says why and the session runs on dbdesk's folder; the next start tries again. An MCP
client still configured with `/Applications/dbdesk.app/Contents/MacOS/dbdesk` starts the
server, which says in the client's log that the name goes away in 0.16. The window title, menus,
About and Welcome say DbRover; the command, crates, packages, folders, keychain service and MCP
server are `dbrover`; the macOS bundle is `DbRover.app` (`io.github.navasvarela.dbrover`),
with a `dbdesk` link beside the binary. dbrover.org serves the site and the manual, dbdesk.org
redirects to it path for path, and the download buttons keep linking 0.12.0's `dbdesk-*`
files until 0.13.0 is out. Covered by the migration's tests against temporary folders (every
file and the consoles tree, history rows still in the write-ahead log, the logs left behind,
nothing done twice, a crash's staging folder replaced, a failed copy leaving no new folder, two
processes taking turns), the password fallback's tests, the notice's UI test, the alias check,
and tests against a local stand-in for GitHub that the release notice and the updater follow a
renamed repository's redirects and still check the package's signature. Not checked yet: the
update from a real 0.12.0 install, on macOS and with the AppImage, which needs the 0.13.0
release (the plan's exit).

## Database track

More engines, in order of how many people use them. The full plan, with the rankings, what
each engine needs and the open decisions, is in [More databases](databases.md).

- **DB0 — Groundwork:**
  - dialect facts gathered in one module;
  - TLS for network connections, PostgreSQL first;
  - one data source form shared by every server engine;
  - one CI container per engine.
- **DB1 — MySQL and MariaDB:** one driver on `mysql_async`, with cancel by `KILL QUERY` and
  `SHOW CREATE` definitions.
- **DB2 — SQL Server:** `tiberius`, SQL Server logins first, `GO` batches, XML plans.
- **DB3 — DuckDB:** files and in-memory data sources for querying CSV and Parquet, if the
  bundled engine keeps the downloads small enough.
- **DB4 — ClickHouse:** the official `clickhouse` crate over HTTP and HTTPS, results streamed
  in a self-describing format, cancel by `query_id`, no transactions and a read-only grid.
- **DB5 — Oracle:** after R2, because its client needs Oracle's own library installed
  separately.

**DB0 demo note:** built in #26, #27 and #28. Run `docker compose up -d --wait`: besides the
usual PostgreSQL, a second one on port 55443 refuses unencrypted connections. Add it as a data
source with **TLS** `disable` and **Test connection** fails with *pg_hba.conf rejects connection
… no encryption*; pick `require` and it connects. Pick `verify-full` and it fails with
*UnknownIssuer*, until **CA file** points at `docker/postgres-tls/ca.crt`. Browsing, running
and ⌘. cancel all work over TLS. Old `data_sources.toml` files load with `prefer`, and the TLS
choice is a `[data_source.tls]` table. Underneath, every per-dialect fact (lexer rules,
`sqlparser` dialect, known parser gaps, functions, `EXPLAIN` prefix, system names) is a method
in `dbrover-sql`'s `dialect` module: non-test matches on `Dialect`, `DriverKind` or
`ConnectionConfig` went from 31 in 16 files to 19 in 5. Host, port, database, user, password
and TLS are one `ServerConfig` in core and one `ServerFields` section in the dialog, which a
new server engine reuses. CI starts every compose service and exports the URLs listed in
`test-servers.env`, so a new engine's container touches those two files only. Covered by the
TLS driver tests against both servers (encrypted per `pg_stat_ssl`, cancel and browsing over
TLS, each refusal), serde tests for old and new files, form tests for every TLS mode, and a UI
test that picks `verify-full` with a CA file and saves it.

**DB1 demo note:** built in #32, #35, #36 and #37. `docker compose up -d --wait` now also
starts MySQL 8.4 (port 55306) and MariaDB 11.4 (port 55307). **+** → **MySQL / MariaDB** opens
the shared server form (`localhost:3306`, database `mysql`, user `root`); **Test connection**
says "Connected to MySQL 8.4.…" or "MariaDB 11.4.…", over TLS by default. The explorer lists
each database as a schema, with tables, views, functions, procedures and events, and columns,
indexes, constraints and triggers under tables; **Show definition** gives `SHOW CREATE …`,
tables included. Run `SELECT 1 FROM DUAL WHERE SLEEP(60) = 0` and ⌘. stops it through
`KILL QUERY` on a second connection. **Open data** on a table and edit a cell: the `UPDATE`
uses backticks and doubles backslashes. Scripts split on `DELIMITER //`, `"text"` is a string,
`#` starts a comment, and ⌥⌘E explains as a tree on MySQL 8. In manual commit mode, `CREATE
TABLE` asks first, since MySQL commits it and the open transaction at once. Underneath:
`Quoting` and the default schema became per-dialect and per-config facts, the conformance suite
uses SQL all three engines accept, and its describe check follows the server's
`lower_case_table_names`. Covered by the whole conformance suite on both servers in CI, driver
tests for the catalog, definitions and TLS, an engine test of grid edits in MySQL's form, lexer,
splitter, syntax-check and formatter corpora for the dialect, a UI test that adds a MySQL data
source, and unit tests for the implicit-commit warning and the tree explain.

**DB2 demo note:** built in #39, #42 and #44, the first milestone delivered as a
native stack of pull requests. `docker compose up -d --wait` now also starts SQL Server 2022 (port 51433; on an
Apple-silicon Mac it runs emulated, slowly). **+** → **SQL Server** opens the shared server form
(`localhost:1433`, database `master`, user `sa`); **Test connection** says "Connected to SQL
Server 16.0.…", encrypted by default. The explorer lists every database the login may open, then
schemas, then tables, views, functions, procedures, sequences and synonyms, with columns,
indexes, constraints and triggers under tables; **Show definition** gives the stored source of
views, routines and triggers. Run `WAITFOR DELAY '00:01:00'` and ⌘. stops it with TDS's own
cancel, which needs no permission; the console stays usable. Scripts split on `GO` lines, a
procedure's body runs to the next `GO`, `[names]` and `N'…'` are single tokens, and `SELECT TOP
(10)` formats on one line. ⌥⌘E switches `SHOWPLAN_XML` on around the statement and off after it,
and **View value** shows the plan indented. **Open data** on a table and edit a cell: the `UPDATE`
uses brackets and an `N'…'` literal, so `Zoë 李` survives. Underneath: `tiberius` is pinned to
tiberius-rs/tiberius#460's commit, which fixes its cancel (0.13.0 left the client a reply behind
after one); validation asks `sp_describe_first_result_set`, since `SET NOEXEC ON` lets a
misspelt table through; and the conformance suite takes a `Spelling` for `#temporary` tables and
`BEGIN TRANSACTION`. Covered by the whole conformance suite against SQL Server in CI, driver
tests for the catalog, definitions, TLS modes, value formatting and cancelling a result still
arriving, engine tests of grid edits and explain, lexer, splitter, syntax-check and formatter
corpora for the dialect, and a UI test that adds a SQL Server data source. Not tried: connecting
to Azure SQL, for want of an account.

**DB3 demo note:** built in #49, #52 and #55, as a native stack. **+** → **DuckDB**
opens a form with **File** (with **Browse…**, **New…** and **Read-only**, as for SQLite) or **In
memory**; **Test connection** says "Connected to DuckDB 1.5.6", and nothing is installed:
DuckDB is compiled into DbRover. In an in-memory data source, `SELECT * FROM
'/path/orders.parquet'` or `read_csv(…)` queries files directly. The explorer lists the database
(and attached ones), schemas, tables, views, macros and sequences, and **Show definition** gives
DuckDB's own `CREATE` statement, tables included. A trillion-row cross join stops at ⌘., `EXPLAIN`
shows DuckDB's text plan, and editing a cell writes a standard `UPDATE`, refused inside an open
transaction since DuckDB has no savepoints. The downloads grow by about 13 MB (the stripped
binary from 27.0 MB to 68.0 MB), inside the 30 MB budget. Underneath: rows arrive as Arrow
chunks and are formatted by Arrow, statements without rows answer with a status the driver reads
to the end, and `Command::CreateDatabaseFile` creates SQLite and DuckDB files alike. Covered by
the whole conformance suite on DuckDB in every CI job, driver tests for the catalog, definitions,
value formatting, status results and reading a Parquet file from memory, an engine test of grid
edits, lexer, syntax-check and formatter corpora for the dialect, and a UI test that adds an
in-memory DuckDB data source.

**DB4 demo note:** built in #56, #60 and #61, as a native stack. `docker
compose up -d --wait` now also starts ClickHouse 25.8, over HTTP on port 58123 and HTTPS on
58443. **+** → **ClickHouse** opens the shared server form (`localhost:8123`, database and user
`default`) with TLS `disable`, `require` or `verify-full`; choosing `require` moves the port to
8443. **Test connection** says "Connected to ClickHouse 25.8.33.6", over HTTPS with
`docker/postgres-tls/ca.crt` as the CA file. The explorer lists databases, then tables, views,
materialized views and dictionaries, with columns and data-skipping indexes, and **Show
definition** gives ClickHouse's `CREATE` statement. `SELECT number FROM numbers(10000000)`
pages 500 rows at a time, and running anything else stops the rest at once; `SELECT
sum(number) FROM numbers(1000000000000)` stops at ⌘.. `USE`, `SET` and temporary tables last
from run to run, `EXPLAIN` shows the plan a step per row, results are read-only (hover over
**Read-only** for why), and there is no transaction mode. **Format** keeps `toDate` and
`countIf` as typed. The downloads grow by about half a megabyte. Underneath: one HTTP session
per console, `KILL QUERY … SYNC` by `query_id` for ⌘. and for abandoned results, `EXPLAIN AST`
then `EXPLAIN PLAN` for the linter, and the rustls configuration shared with PostgreSQL in
`dbrover-tls`. Covered by the conformance suite without transactions or table descriptions on
ClickHouse in CI, driver tests for TLS, value formats, the session, paging and abandoning ten
million rows, and the catalog with definitions, an engine test of a session across runs,
lexer, syntax-check and formatter corpora for the dialect, and UI tests of the form's TLS port
and read-only results.

## Cloud and big data track

Managed databases signed into with a cloud account, data in object storage, and the cloud
warehouses. Planned, not scheduled. The providers come in this order: AWS, then Google Cloud,
then Azure, both across the milestones and within each one. The full plan, with the order, the
shared groundwork and the open decisions, is in [Cloud and big data](cloud-data.md).

- **C0 — Groundwork** (built, in eight layers, 2026-11-02, after W8), on what N5 built (AWS's
  sign-in and DynamoDB's cost guard). Planned in
  [Cloud and big data](cloud-data.md#c0--cloud-sign-in-cost-guards-and-jobs). In layers, one PR
  each:
  - **C0a — Plan:** C0's layers, decisions and risks, and this entry.
  - **C0b — Google Cloud sign-in:** Application Default Credentials (a user's refresh token or
    a service account's key), and a token cache shared by every provider.
  - **C0c — Microsoft Entra ID sign-in:** a token from the Azure CLI's or the Azure Developer
    CLI's sign-in, run without a shell.
  - **C0d — Databases signed into with a cloud account:** PostgreSQL, MySQL and SQL Server take
    an RDS IAM token, a Google Cloud token or an Entra ID token in place of a password, fetched
    on every connection and never stored.
  - **C0e — Cost guards per data source:** a cost estimate (a whole table, or bytes) judged by
    one function against the data source's guard, with a byte limit beside N5's switch.
  - **C0f — Queries as jobs:** submit, poll, page and cancel by id, built once; a progress line
    (rows, bytes, time) while a statement runs, ClickHouse first.
  - **C0g — Searching a catalog without loading it:** **Found on the server** in the explorer,
    PostgreSQL and SQLite first.
  - **C0h — Manual:** a chapter on cloud sign-in and costs, and the demo note.

  Nothing is tried against a real cloud account while building C0: providers are tested with
  local stand-ins, and the live checks are listed in the demo note.

  **Exit:** an RDS PostgreSQL database connects with an AWS profile and no password, and keeps
  working past the token's 15-minute lifetime (with stand-ins in CI; by hand against RDS).

  **C0 demo note:** the parts that need no cloud account first.
  - *Progress:* run `docker compose up -d --wait clickhouse`, add a **ClickHouse** data source
    on `localhost:58123` (user and password `dbrover`), and run `SELECT sum(number) FROM
    numbers(1000000000000)`. After a second the status line reads `Running… 1 s · … rows ·
    … GB read` and moves on; ⌘. stops it.
  - *Searching:* on any SQLite or PostgreSQL data source, expand only the data source, then
    type part of a table's name in the explorer's filter: **Found on the server** lists it with
    its schema, and **Open data** on it opens its rows.
  - *Cost guard:* DynamoDB's works as in N5's note (**Read all of orders?**). The byte limit
    (`ask_above_bytes`) waits for an engine that estimates bytes.
  - *Cloud sign-in, by hand with real accounts* (not tried while building C0): an RDS
    PostgreSQL instance with IAM authentication, **Sign in with** **AWS IAM**, a profile and the
    region, and a user granted `rds_iam`: it connects with no password, and a console opened
    after 15 minutes connects too. The same on RDS MySQL (TLS `require`), on Cloud SQL with
    **Google Cloud** after `gcloud auth application-default login`, and on Azure Database for
    PostgreSQL and Azure SQL with **Microsoft Entra ID** after `az login`.

- **C1 — Managed databases** (built, in seven layers, 2026-11-03, after C0): RDS, Aurora and Redshift; Cloud
  SQL; Azure SQL, Azure Database, and Synapse's and Fabric's SQL endpoints; and Neon, Supabase
  and ClickHouse Cloud, through the drivers DbRover has, with presets in the data source
  dialog. Planned in [Cloud and big data](cloud-data.md#c1--managed-databases). In layers, one
  PR each:
  - **C1a — Plan:** C1's layers, decisions and risks, and this entry.
  - **C1b — Managed services:** one table of every service's driver, port, TLS mode, sign-ins
    and host names, and the service a connection finds itself on.
  - **C1c — PostgreSQL behind a transaction pooler:** the driver's own queries as unnamed
    statements, for Neon's and Supabase's poolers, tried behind PgBouncer.
  - **C1d — Redshift:** recognised from `version()`, and browsed through its `svv_all_*` views.
  - **C1e — Synapse and Fabric:** recognised from `SERVERPROPERTY('EngineEdition')`, with the
    explorer and the object helpers narrowed to what each warehouse supports.
  - **C1f — Presets in the data source dialog:** a submenu per cloud in **New data source**,
    and a **Service** row for a data source on a service.
  - **C1g — Manual:** a page per provider, and the demo note.

  Nothing is tried against a real cloud account while building C1: each difference is tried
  on a local stand-in (PgBouncer, views imitating Redshift's, SQL Server with a warehouse
  forced), and the live checks are listed in the demo note.

  **Exit:** each service on the list connects, browses and runs the conformance suite where an
  account is available (by hand, with the user's accounts); a short page in the manual per
  provider.

  **C1 demo note:** the parts that need no cloud account first.
  - *Presets:* **New data source › Microsoft Azure › Microsoft Fabric** opens a SQL Server
    dialog on port 1433 with TLS `verify-full`, **Sign in with** **Microsoft Entra ID**, a
    **Service** row and the line *Signs in only with Microsoft Entra ID*; switching **Sign in
    with** to a password and saving says *This service signs in only with Microsoft Entra ID*.
    On a new PostgreSQL data source, typing `ep-x-123-pooler.eu-central-1.aws.neon.tech` as
    the host brings up **Service: Neon**.
  - *Behind a pooler:* run `docker compose up -d --wait pgbouncer`, add a **PostgreSQL** data
    source on `localhost:56432` (user, password and database `dbrover`), and two consoles: the
    explorer browses down to columns and **Show definition** works, and a console's statement
    is checked as it is typed, on PgBouncer in transaction mode with prepared statements off.
  - *Synapse, Fabric and Redshift* can't be shown without their services: their trees were
    tried only in the driver tests, on SQL Server with each warehouse forced and on PostgreSQL
    with views imitating Redshift's.
  - *By hand, with real accounts* (not tried while building C1), each listed at the end of its
    manual page: RDS and Aurora PostgreSQL and MySQL (password and AWS IAM, `require` then
    `verify-full` with RDS's bundle); Redshift provisioned and Serverless (browse, an external
    table, **Show definition**, search); Cloud SQL for PostgreSQL, MySQL and SQL Server
    (directly and through the Auth Proxy); Azure Database for PostgreSQL and MySQL (password
    and Entra ID); Azure SQL from outside Azure and from an Azure VM (the gateway redirect);
    Synapse dedicated and serverless pools; a Fabric warehouse and SQL analytics endpoint;
    Neon's pooled and direct hosts; Supabase's session pooler, transaction pooler and direct
    host; and ClickHouse Cloud, woken from idle. Each should connect, browse and run the
    conformance suite.
- **C2 — Object storage and table formats** (built, in nine layers, 2026-11-04, after C1):
  Parquet, CSV and JSON in S3, Google Cloud Storage and Azure Blob Storage, Iceberg and Delta
  tables, and MotherDuck, all through DuckDB and the extensions it downloads on first use.
  Planned in
  [Cloud and big data](cloud-data.md#c2--object-storage-and-table-formats-duckdb). In layers,
  one PR each:
  - **C2a — Plan:** C2's layers, decisions and risks, and this entry.
  - **C2b — A bucket in a DuckDB data source's settings:** the provider, bucket, region,
    endpoint and sign-in, saved in `data_sources.toml`, with an access key's secret in the
    keychain.
  - **C2c — Reading S3 through DuckDB:** C0's AWS sign-in, an access key or none, made into a
    temporary DuckDB secret and made again before it expires; MinIO among the test servers.
  - **C2d — The bucket in the explorer:** a level at a time with a delimiter, a thousand keys a
    page; files' columns and **Open data**.
  - **C2e — Iceberg and Delta tables:** found from their folders and opened with
    `iceberg_scan` and `delta_scan`.
  - **C2f — Google Cloud Storage and Azure Blob Storage:** C0's Google and Entra ID tokens as
    DuckDB secrets, and each provider's listing; fake-gcs-server among the test servers.
  - **C2g — MotherDuck:** an `md:` database, with its token in the keychain.
  - **C2h — The data source dialog:** a **Bucket** section, and MotherDuck beside **File** and
    **In memory**.
  - **C2i — Manual:** a page on object storage and MotherDuck, and the demo note.

  Nothing is tried against a real cloud account while building C2: S3 is tried on MinIO,
  Google Cloud Storage on fake-gcs-server, Azure's listing on its documented answers, and
  MotherDuck's connection string by unit tests; the live checks are listed in the demo note.

  **Exit:** query `s3://bucket/path/*.parquet` and an Iceberg table from a MinIO container in
  CI with no AWS account.

  **C2 demo note:** the parts that need no cloud account first.
  - *A bucket on MinIO:* run `docker compose up -d --wait minio`, add a **DuckDB** data source
    **In memory**, tick **Read from a bucket**, and type **Bucket name** `dbrover`,
    **Endpoint** `http://localhost:59000`, **Sign in with** **Access key**, **Access key**
    `dbrover` and **Secret key** `dbrover-test`. The explorer shows **dbrover** under it, with
    `sales/` (folders `year=2025`, `year=2026`), `warehouse/` and `customers.csv`; a Parquet
    file expands to its columns, `year` included, and **Open data** shows its rows. In a
    console, `SELECT count(*), sum(amount) FROM 's3://dbrover/sales/*/*.parquet'` gives 15 and
    300.00. The first query downloads DuckDB's `httpfs` (16 MB).
  - *Iceberg and Delta:* under `warehouse/shop/orders` the first node is **orders**, *Iceberg
    table*, and under `warehouse/products` **products**, *Delta table*; **Open data** on each
    shows four rows (DuckDB downloads `iceberg`, `avro` and `delta` the first time).
  - *Google Cloud Storage's stand-in:* `docker compose up -d --wait fake-gcs` serves the same
    files as `gs://dbrover` at `http://localhost:59100`; it takes any token, so it can be
    tried with **None (public)** and that endpoint.
  - *Offline:* with the network off and a DuckDB version whose `httpfs` was never downloaded,
    the first bucket query says DuckDB couldn't download its httpfs extension and how to
    install it from a file; the database's own tables still work.
  - *By hand, with real accounts* (not tried while building C2), as the manual's page lists:
    an S3 bucket with an AWS profile whose credentials expire (IAM Identity Center or a role)
    used past their hour, a public bucket, and Cloudflare R2; Google Cloud Storage with
    Application Default Credentials and a service account's key; an Azure container with
    `az login`, a private endpoint and a public container; Iceberg and Delta tables written by
    Spark, Glue, Snowflake or Databricks; and a MotherDuck database with a token, read-only
    too.
- **C3 — Athena and Trino** (built, in nine layers, 2026-11-05, after C2): Athena over AWS's API with C0's
  AWS sign-in, the Glue Data Catalog in the explorer, the bytes each query scanned and a
  per-query limit; then Trino over its HTTP protocol, for Starburst and Presto too, with the
  same dialect. Planned in [Cloud and big data](cloud-data.md#c3--athena-and-trino). Rows come
  as text through today's cursors; RS6's batches aren't needed first (see
  [Rows and columnar batches](cloud-data.md#rows-and-columnar-batches)). In layers, one PR
  each:
  - **C3a — Plan:** C3's layers, decisions and risks, this entry, and RS6's.
  - **C3b — The Trino dialect:** quoting, functions, `EXPLAIN`, system schemas and a corpus of
    Trino's and Athena's statements, shared by both engines.
  - **C3c — Athena: settings and queries as jobs:** a data source with a profile, region,
    workgroup, catalog, database and output location, run through C0's `JobService` on
    `aws-sdk-athena`; tested against exchanges replayed on this machine.
  - **C3d — The Glue Data Catalog in the explorer:** catalogs, databases, tables and views a
    page at a time, columns and partition keys, **Show definition**.
  - **C3e — Athena in the data source dialog:** **Amazon Athena** under **Amazon Web
    Services**, its logo, and the MCP server's read-only mode.
  - **C3f — Bytes scanned and the per-query limit:** what each statement scanned, in the
    console and the history; the data source's limit as the workgroup's cutoff where it has
    none.
  - **C3g — Trino:** a driver over Trino's HTTP protocol (submit, then follow `nextUri`), with
    session headers, cancel, progress and catalogs on top; Presto's header spelling; Trino's
    container in the nightly job.
  - **C3h — Trino in the data source dialog:** **Trino**, with Starburst Galaxy as a service.
  - **C3i — Manual:** a page on Athena and Trino, and the demo note.

  Nothing is tried against a real AWS account while building C3: Athena is tested against
  exchanges written from its API reference and replayed on this machine, Trino against its
  container (nightly) and a small server answering its protocol (every pull request); the live
  checks are listed in the demo note, with a test the user runs by hand against Athena.

  **Exit:** Athena tested with replayed exchanges in CI and tried live by the user; the
  conformance suite against Trino's container in the nightly job.

  **C3 demo note:** the parts that need no cloud account first.
  - *Trino:* run `docker compose --profile nightly up -d --wait trino` (1.04 GB to download the
    first time), add a **Trino / Presto** data source on `localhost`, port `58080`, user
    `dbrover`, **Catalog** `memory`, **Schema** `default`. The explorer shows **memory** and
    **tpch** (tick **System** for **system**); under **tpch › tiny › nation** are its columns,
    and **Open data** runs `SELECT * FROM tpch.tiny.nation LIMIT 1000`. In a console, type
    `SELECT * FROM nation_x`: it is underlined as an unknown table before it runs. Run
    `SELECT sum(quantity) FROM tpch.sf1000.lineitem`: the status line counts rows and bytes
    read, and ⌘. stops it. `USE tpch.tiny`, then `SELECT count(*) FROM nation` gives 25;
    after `CREATE TABLE t (regionkey bigint, name varchar)`, `INSERT INTO t SELECT regionkey,
    name FROM tpch.tiny.region` says 5 rows affected.
  - *Athena's dialog:* **New data source › Amazon Web Services › Amazon Athena** opens a dialog
    with **Sign in with**, **Profile**, **Region**, **Workgroup** (hint `primary`), **Catalog**
    (`AwsDataCatalog`), **Database** (`default`), **Output location** and **Stop queries
    above**. `5O` in the last is refused when saving, `0.5` saves as `ask_above_bytes =
    500000000`. Without an account it can't connect; its driver's tests replay Athena's
    exchanges.
  - *Starburst Galaxy:* **Other cloud services › Starburst Galaxy** opens Trino's dialog on 443
    with `verify-full` and the note on its user.
  - *By hand, with real accounts* (not tried while building C3), as the manual's page lists:
    - Athena: `DBROVER_TEST_ATHENA_LIVE=profile,region,workgroup[,s3://bucket/prefix/] cargo
      test -p dbrover-driver-athena live_athena -- --ignored` runs the driver's own checks
      (the header row, `NULL` and empty text, an error's place, cancel). Then in the app:
      browse a Glue database with a partitioned table, an Iceberg table and a view, **Show
      definition** of each, **Open data**; run a query and see `· … read` after it; set **Stop
      queries above** to `0.01` on a workgroup without a limit and run a query over a large
      table, which stops; and on a workgroup with its own limit, see Test connection name it.
      Check whether bytes scanned grow while a query runs, and an `INSERT`'s row count. Any
      answer that differs from the replayed exchanges goes into
      `crates/dbrover-driver-athena/src/tests/exchanges/`.
    - Starburst Galaxy: a cluster with a user and password over HTTPS, a catalog of its own.
    - Starburst Enterprise and Presto (`prestodb/presto`), with **Protocol** set to Presto for
      the latter: connect, browse, run, cancel.
- **C4 — BigQuery** (built, in eight layers, 2026-11-08, after C3): BigQuery over its REST jobs API with C0b's
  Google sign-in, GoogleSQL, projects, datasets and tables in the explorer, a dry run before
  every statement that shows the bytes it will scan, and `maximumBytesBilled` from C0's limit.
  Planned in [Cloud and big data](cloud-data.md#c4--bigquery). Rows come as text through
  today's cursors; BigQuery's Storage Read API, and so RS6, aren't needed first (see
  [Rows and columnar batches in C4](cloud-data.md#rows-and-columnar-batches-in-c4)). In
  layers, one PR each:
  - **C4a — Plan:** C4's layers, decisions and risks, this entry, and RS6's.
  - **C4b — The GoogleSQL dialect:** backquoted paths, `#` comments, BigQuery's strings,
    functions and writing verbs, with a corpus of its statements.
  - **C4c — BigQuery: settings and queries as jobs:** a data source with a sign-in, project,
    dataset, location and limit, run through C0's `JobService` over BigQuery's REST API;
    tested against exchanges replayed on this machine.
  - **C4d — Projects, datasets and tables in the explorer:** each level a page at a time,
    nested columns, partitioning and clustering, **Show definition**; the emulator in the
    nightly job.
  - **C4e — The dry run and the byte limit:** an estimate before every statement and under the
    editor as it is typed, the limit asked about and sent as `maximumBytesBilled`, and what
    each statement read.
  - **C4f — Open data for free:** a table's rows read with `tabledata.list`, not a billed
    query.
  - **C4g — BigQuery in the data source dialog:** **BigQuery** under **Google Cloud**, its
    logo, a 1 GB limit by default, and the MCP server's read-only mode.
  - **C4h — Manual:** a page on BigQuery, and the demo note.

  Nothing is tried against a real Google Cloud project while building C4: BigQuery is tested
  against exchanges written from its REST reference and replayed on this machine (every pull
  request) and against the community emulator (nightly), and the live checks are listed in
  the demo note, with a test the user runs by hand.

  **Exit:** BigQuery tested with replayed exchanges in CI and the emulator nightly, and tried
  live by the user: a query over a public dataset shows its estimate as it is typed, asks
  above the limit, and shows what it read.

  **C4 demo note:** the parts that need no Google account first.
  - *The emulator:* run `docker compose --profile nightly up -d --wait bigquery` (93 MB to
    download the first time), then **New data source › Google Cloud › BigQuery** with **Sign in
    with** Emulator, **Endpoint** `http://localhost:59050` and **Project** `dbrover`; **Test
    connection** says *project dbrover*. The explorer shows **dbrover › shop** with
    **customers** and **orders**, and under **orders** its columns with their GoogleSQL types
    (`INT64`, `NUMERIC`, `TIMESTAMP`). **Show definition** on **orders** writes its `CREATE
    TABLE`. **Open data** on **customers** shows Ada and Grace with `· 0 bytes read`: the rows
    came from the free table preview, not a query. In a console, `SELECT customer, SUM(total)
    FROM shop.orders GROUP BY customer` runs as a job and gives three rows, one of them for the
    order without a customer. The emulator runs a dry run's query and ignores the byte
    limit, so the estimate and the question above the limit can't be tried on it.
  - *The dialog:* **Ask above** starts at `1`; `5O` is refused when saving, `0.5` saves as
    `ask_above_bytes = 500000000`. **Credentials file** without a file, and **Emulator** without
    an endpoint, are refused. **MCP credentials file** sits under the safety level. DynamoDB and
    Athena are now only under **Amazon Web Services**, BigQuery only under **Google Cloud**.
  - *By hand, with a Google Cloud project* (not tried while building C4), as the manual's page
    lists. Queries over public datasets are billed to your project, within its free TiB a month
    at these sizes:
    - `gcloud auth application-default login`, then `DBROVER_TEST_BIGQUERY_LIVE=my-project
      cargo test -p dbrover-driver-bigquery live_bigquery -- --ignored` runs the driver's own
      checks: `NULL` and empty text, a `TIMESTAMP`, an array and a record, an error's place, and
      cancel. Again with `DBROVER_TEST_BIGQUERY_LIVE=my-project,key.json` for a service
      account's key.
    - In the app, with **Other projects** `bigquery-public-data`: browse **samples**, and a
      partitioned table (`bigquery-public-data.google_trends.top_terms`, by day); **Show
      definition** of a table and of a view; **Open data** on `samples.wikipedia`, which says
      `· 0 bytes read`.
    - Type `SELECT title FROM \`bigquery-public-data.samples.wikipedia\``: the toolbar says
      **Will scan** some GB as it is typed, and a misspelt column is underlined where
      BigQuery points. Run it with **Ask above** at 1: the console asks, **Scan anyway** runs
      it, the status line counts bytes while it runs, and `· … read` follows it.
    - With **Ask above** at `0.005` (5 MB), run `SELECT * FROM
      \`bigquery-public-data.samples.shakespeare\` LIMIT 5`: the dry run says about 6 MB,
      so the console asks; and a query whose dry run says less than 5 MB but which BigQuery
      bills at its 10 MiB minimum should be refused by BigQuery for its *maximum bytes billed*,
      with DbRover's explanation. Check that, and its wording.
    - In a dataset of your own: `CREATE TABLE`, an `INSERT` and an `UPDATE`, whose row counts
      the console should show; a project in `europe-west2` with **Location** set; and an **MCP
      credentials file** for a service account with only **BigQuery Data Viewer** and
      **BigQuery Job User**, served to an MCP client, which can query but not change a table.
    - Any answer that differs from the replayed exchanges goes into
      `crates/dbrover-driver-bigquery/src/tests/exchanges/`.
- **C5 — Snowflake** (built, in nine layers, 2026-11-23, after RS9 and C4): Snowflake over its SQL API, signed
  in with a key pair, a programmatic access token or an OAuth token, its dialect, databases,
  schemas and objects in the explorer through `SHOW` commands that need no warehouse, a
  warehouse and role per console, a time limit Snowflake keeps as C0's time budget, and RS7's
  handoff through `COPY INTO`. Planned in [Cloud and big data](cloud-data.md#c5--snowflake).
  The SQL API answers in JSON, not Arrow, so rows come as text through today's cursors and
  RS6's batches aren't used (see
  [Rows and columnar batches in C5](cloud-data.md#rows-and-columnar-batches-in-c5)). In layers,
  one PR each:
  - **C5a — Plan:** C5's layers, decisions, risks and open questions, and this entry.
  - **C5b — The Snowflake dialect:** quoting and upper-case folding, `$$` strings, `//`
    comments, functions, `EXPLAIN` and the writing verbs, with a corpus of its statements.
  - **C5c — Snowflake's sign-in:** a JWT signed with the user's RSA key (encrypted or not),
    and programmatic access and OAuth tokens, in `dbrover-cloud`.
  - **C5d — Snowflake: settings and statements as jobs:** a data source with an account, user,
    sign-in, warehouse, role, database and schema, run through C0's `JobService` over the SQL
    API, with each connection's context changed by `USE`; tested against exchanges replayed on
    this machine.
  - **C5e — Databases, schemas and objects in the explorer:** each level from a `SHOW` a page at
    a time, columns, **Show definition**, **Found on the server**, none of it resuming a
    warehouse.
  - **C5f — The time limit and the warehouse:** C0's time budget sent as each statement's
    `timeout`, and the warehouse's size and state in Test connection.
  - **C5g — Snowflake in the data source dialog:** **Snowflake** under **Other cloud
    services**, its logo, a 10-minute limit by default, and the MCP server's read-only mode
    with an MCP role.
  - **C5h — The handoff:** a large result unloaded as Parquet with `COPY INTO` through a
    storage integration, for reports.
  - **C5i — Manual:** a page on Snowflake, the demo note and the exit test.

  Nothing is tried against a real Snowflake account while building C5: Snowflake is tested
  against exchanges written from its SQL API reference and replayed on this machine (every
  pull request); there is no emulator of the SQL API. The live checks are listed in the demo
  note, with a test the user runs by hand.

  **Exit:** Snowflake tested with replayed exchanges in CI, through one test of the whole of C5,
  and tried live by the user: a key-pair data source browses without resuming its warehouse,
  pages a query's partitions, moves one console to another warehouse with `USE`, and has a
  statement past its time limit stopped by Snowflake.

  **C5 demo note:** there is no emulator of Snowflake's SQL API, so what needs no account is the
  dialog and the replayed tests.
  - *The dialog:* **New data source › Other cloud services › Snowflake** opens a dialog with
    **Account**, **User**, **Sign in with** (Key pair, Access token, OAuth), **Private key
    file**, **Passphrase**, **Warehouse**, **Role**, **Database**, **Schema**, **Storage
    integration** and **Stop statements after** at `10`. Saving without a key file says
    *Private key file is required to sign in with a key pair.*; `0` or `ten` in the limit is
    refused, `0.5` saves as `stop_after_seconds = 30`. **OAuth** offers **Token from a
    command**. The read-only level's MCP row is **MCP role**.
  - *The replayed exit:* `cargo test -p dbrover-driver-snowflake c5_exit` runs one data source
    through every layer, against `crates/dbrover-driver-snowflake/src/tests/exchanges/exit.json`.
  - *By hand, with a Snowflake account* (not tried while building C5; a trial account is
    enough), as the manual's page lists:
    - Make a key pair and set it on your user (the manual's commands), then
      `DBROVER_TEST_SNOWFLAKE_LIVE=myorg-myaccount,JANE,/path/rsa_key.p8,COMPUTE_WH cargo test
      -p dbrover-driver-snowflake live_snowflake -- --ignored` (with
      `DBROVER_TEST_SNOWFLAKE_PASSPHRASE` for an encrypted key): `NULL` and empty text, a
      `NUMBER(10,2)`, a `DATE`, timestamps, a `VARIANT`, 200,000 rows of
      `SNOWFLAKE_SAMPLE_DATA.TPCH_SF1.CUSTOMER` over several partitions, and an error's place.
    - In the app, with the warehouse suspended: Test connection says *suspended*, and
      browsing `SNOWFLAKE_SAMPLE_DATA` down to a column, **Show definition** of a table and
      of a view, and **Found on the server** leave it suspended (Snowsight's warehouse page or
      `SHOW WAREHOUSES` says so). **Open data** resumes it.
    - With **Stop statements after** at `0.5`, run `SELECT COUNT(*) FROM
      SNOWFLAKE_SAMPLE_DATA.TPCH_SF1000.LINEITEM l1, SNOWFLAKE_SAMPLE_DATA.TPCH_SF1000.LINEITEM
      l2`: Snowflake stops it after 30 s, and DbRover says which limit stopped it. Note the 408's
      code and message; set a warehouse's `STATEMENT_TIMEOUT_IN_SECONDS` lower and higher than
      the data source's and see which wins.
    - `USE WAREHOUSE` and `USE ROLE` in one console (try a name in lower case), and see that
      another console still runs on the data source's.
    - Sign in with a programmatic access token, and with an OAuth token from a command.
    - A report with `handoff = { data_source = "lake", prefix = "dbrover-tmp/" }` on a storage
      integration for that S3 bucket.
    - Any answer that differs from the replayed exchanges goes into
      `crates/dbrover-driver-snowflake/src/tests/exchanges/`.
- **C6 — Databricks SQL** (built, in nine layers, 2026-11-24, after C5): Databricks's SQL warehouses over the
  Statement Execution API, signed in with a personal access token, a service principal's OAuth
  secret, the Databricks CLI or the Azure CLI, its dialect, Unity Catalog's catalogs, schemas and
  tables in the explorer through Unity Catalog's REST API, which starts no warehouse, a catalog
  and schema per console, C5's time limit kept by DbRover cancelling at the poll past it, and
  reports reading Arrow through the API's external links. Planned in
  [Cloud and big data](cloud-data.md#c6--databricks-sql). Unlike Snowflake's, Databricks's API
  answers in Arrow, as `ARROW_STREAM` through external links, which is both RS6's columnar path
  and C6's handoff (see
  [Rows and columnar batches in C6](cloud-data.md#rows-and-columnar-batches-in-c6)). In layers,
  one PR each:
  - **C6a — Plan:** C6's layers, decisions, risks and open questions, and this entry.
  - **C6b — The Databricks dialect:** backticks and lower-case names, strings in either quote,
    functions, `EXPLAIN` and the writing verbs (Delta's `MERGE`, `OPTIMIZE`, `VACUUM`, `RESTORE`
    among them), with a corpus of its statements.
  - **C6c — Databricks's sign-in:** personal access tokens, a service principal's OAuth token,
    the Databricks CLI's `auth token`, and Entra ID for Azure Databricks, in `dbrover-cloud`.
  - **C6d — Databricks: settings and statements as jobs:** a data source with a host, sign-in,
    warehouse, catalog and schema, run through C0's `JobService` over the Statement Execution
    API with results read through external links, each connection's catalog and schema changed
    by `USE`, and what needs a session refused; tested against exchanges replayed on this
    machine.
  - **C6e — Unity Catalog in the explorer:** catalogs, schemas, tables, views, materialized
    views, streaming tables and volumes, a page at a time from Unity Catalog's REST API, columns,
    **Show definition** and **Found on the server**, none of it starting a warehouse.
  - **C6f — The time limit and the warehouse:** C5's time limit kept by cancelling at the poll
    past it, and the warehouse's size, state and own limit in Test connection.
  - **C6g — Databricks in the data source dialog:** **Databricks** under **Other cloud
    services**, its logo, a 10-minute limit by default, and the MCP server's read-only mode with
    an MCP token.
  - **C6h — Reports through external links:** a report source read as Arrow chunks from their
    links, `handoff` refused on Databricks, and `EXPLAIN COST` in Explain report.
  - **C6i — Manual:** a page on Databricks, the demo note and the exit test.

  Nothing is tried against a real Databricks workspace while building C6: Databricks is tested
  against exchanges written from its REST reference and replayed on this machine (every pull
  request), external links and Arrow chunks included; there is no emulator of its own. The live
  checks are listed in the demo note, with a test the user runs by hand.

  **Exit:** Databricks tested with replayed exchanges in CI, through one test of the whole of C6,
  and tried live by the user: a data source browses Unity Catalog without starting its stopped
  warehouse, reads a query's chunks from their links, moves one console to another catalog with
  `USE`, has a statement past its time limit cancelled, and loads a report source as Arrow.

  **C6 demo note:** there is no emulator of Databricks's APIs, so what needs no workspace is the
  dialog and the replayed tests.
  - *The dialog:* **New data source › Other cloud services › Databricks** opens a dialog with
    **Host**, **Sign in with** (Access token, Service principal, Databricks CLI, Azure CLI),
    **Token** or **Client secret**, **Client ID** for a service principal, **Tenant** for the
    Azure CLI, **SQL warehouse**, **Catalog**, **Schema** and **Stop statements after** at `10`.
    Saving without a warehouse says *SQL warehouse is required: Databricks runs every statement
    on one.*; a service principal without its ID, *Client ID is required to sign in as a service
    principal.*; `0` or `ten` in the limit is refused, `0.5` saves as `stop_after_seconds = 30`,
    and `2881` (past two days) is refused. Pasting `/sql/1.0/warehouses/abc123` saves
    `warehouse = "abc123"`. The read-only level's MCP rows are **MCP client ID** and **MCP client
    secret**.
  - *The replayed exit:* `cargo test -p dbrover-driver-databricks c6_exit` runs one data source
    through every layer, against
    `crates/dbrover-driver-databricks/src/tests/exchanges/exit.json`.
  - *By hand, with a Databricks workspace* (not tried while building C6; Free Edition's
    serverless warehouse is enough), as the manual's page lists:
    - `DBROVER_TEST_DATABRICKS_LIVE=dbc-….cloud.databricks.com,<warehouse id>
      DBROVER_TEST_DATABRICKS_TOKEN=dapi… cargo test -p dbrover-driver-databricks
      live_databricks -- --ignored`: `NULL` and empty text, a `DECIMAL(10,2)`, a `DATE`, a
      `TIMESTAMP` and a `TIMESTAMP_NTZ`, binary, an array, a map, a struct and a `VARIANT` (note
      how `JSON_ARRAY` writes each), 200,000 rows of `samples.tpch.lineitem` over several chunks,
      and an error's place.
    - In the app, with the warehouse stopped: Test connection says *stopped*, and browsing
      `samples` down to a column, **Show definition** of a table and of a view, and **Found on
      the server** leave it stopped (the warehouse's page says so). **Open data** starts it.
      Check whether `hive_metastore` is listed, and what its tables show.
    - With **Stop statements after** at `0.5`, run `SELECT count(*) FROM samples.tpch.lineitem
      a, samples.tpch.lineitem b`: DbRover cancels it about 30 s in and says which limit stopped
      it; note Databricks's own message for a cancelled statement.
    - `USE CATALOG samples` and `USE SCHEMA tpch` in one console, and see that another still
      starts in the data source's catalog; `SET ansi_mode = false` is refused.
    - Sign in as a service principal (OAuth for machines), with the Databricks CLI after
      `databricks auth login`, and on Azure Databricks with the Azure CLI after `az login`; and
      with a token that was revoked, to see the words of the refusal.
    - A report whose source reads `samples.tpch.orders` into `[combine]`: its `o_totalprice`
      arrives as a `DECIMAL(18,2)`; **Explain report** shows `EXPLAIN COST` and an estimate.
    - Any answer that differs from the replayed exchanges goes into
      `crates/dbrover-driver-databricks/src/tests/exchanges/`.
- **C7 — Amazon Redshift, signed in with AWS** (built on 2026-11-29, proposed 2026-11-25 and
  chosen 2026-11-29, after C6, its open questions answered the same day with the recommended
  answers): Redshift finished, after C1 reached it with a password and read-only tables.
  Signing in with an AWS profile through Redshift's credentials API, Redshift's own table
  descriptions, materialized views, functions and procedures in the explorer, C5's time limit
  kept by Redshift's `statement_timeout`, and the Redshift Data API for a cluster with no route
  to it. Planned in
  [Cloud and big data](cloud-data.md#c7--amazon-redshift-signed-in-with-aws), with the
  alternatives considered (Iceberg catalogs, and Firestore and Cosmos DB) and why they rank lower.
  In layers, one PR each:
  - **C7a — Plan:** C7's scope, the candidates, the open questions and their answers, C7's
    decisions and risks, and this entry.
  - **C7b — Redshift's IAM sign-in:** a user and password from `GetClusterCredentialsWithIAM`,
    `GetClusterCredentials` or Serverless's `GetCredentials`, asked for on every connection.
  - **C7c — Redshift's table description:** columns with their encoding, distribution and sort
    keys, and the table's layout where the user may read it.
  - **C7d — Materialized views, functions and procedures** in the explorer, with **Show
    definition**.
  - **C7e — The time limit:** **Stop statements after** sent as `statement_timeout`.
  - **C7f — The Data API:** statements as jobs over AWS's HTTPS, a session per console.
  - **C7g — Redshift in the data source dialog:** AWS IAM's rows for Redshift, **Connect
    through**, the time limit and the MCP server's read-only mode.
  - **C7h — Manual:** the manual's Redshift section, the demo note and the exit test.

  Nothing was tried against a real AWS account while building C7: AWS's calls are tested
  against exchanges written from its API references and replayed on this machine, the catalog on
  views imitating Redshift's in the PostgreSQL test server, and the Data API against a test
  server that runs its statements there; the live checks are in the demo note, with a test the
  user runs by hand.

  **Exit:** a Redshift data source signs in with AWS IAM and no password, describes a table with
  its sort key, lists a materialized view and a procedure, has a statement past its time limit
  stopped, and runs a console through the Data API (with replayed exchanges and stand-ins in CI;
  by hand against Redshift).

  **C7 demo note:** Redshift has no emulator, so what needs no account is the dialog and the
  tests against stand-ins.
  - *The dialog:* **New data source › Amazon Web Services › Amazon Redshift**, **Sign in with**
    AWS IAM: under **Profile** and **Region** (its hint *the host's* for a Redshift host) come
    **Redshift** (Provisioned or Serverless, set from the host), **Cluster** or **Workgroup**
    (hinted *examplecluster, from the host*), **Sign in as** (IAM identity or Database user, on
    a provisioned cluster only), **Groups** and **Create the user** for a database user, and
    **Connect through** (the network or the Data API, which hides **TLS** and the SSH rows).
    **Stop statements after** shows `10` for a Serverless host and is empty for a cluster's;
    `1441` is refused. With `localhost` as the host and no cluster named, saving says to name
    the cluster. The MCP row is **MCP profile**.
  - *The exit:* `cargo test -p dbrover-engine --test c7_exit c7_exit`, with the PostgreSQL test
    server up, runs one data source through C7b to C7e and another through the Data API's
    stand-in.
  - *By hand, with an AWS account* (not tried while building C7; a Serverless workgroup at its
    smallest base capacity, with the sample database, is enough), as the manual's page lists:
    - `DBROVER_TEST_REDSHIFT_LIVE=<profile>,<region>,workgroup=<name>,dev,<endpoint host>
      cargo test -p dbrover-engine --test c7_exit live_redshift -- --ignored --nocapture`, and
      the same with `cluster=<id>` on a provisioned cluster: note the user a role signs in as
      (`IAMR:…` is assumed), how the Data API writes a date, a timestamp and a `DECIMAL` (a
      string is assumed), and Redshift's words for the statement stopped at one second
      (taken to be a cancel's).
    - In the app, a cluster signed in as the IAM identity, as a database user with a group,
      and through the Data API: browse `sample_data_dev` down to a column (its encoding and
      keys), a table's line (its size, or why it has none for a user who may not read
      `SVV_TABLE_INFO`), a materialized view (and **Show definition**, `SHOW VIEW`'s answer for
      one), a procedure's **Show definition**, and **Found on the server**.
    - A profile without `redshift:GetClusterCredentialsWithIAM`, to see the words of the
      refusal; a console left idle for over an hour through the Data API, then run again, to
      see the ended session's words; and a connection kept open past its password's 15
      minutes.
    - A `SUPER` column through the Data API, and `SET statement_timeout` in a console.
    - Any answer that differs from the replayed exchanges goes into
      `crates/dbrover-cloud/src/redshift/exchanges/` or
      `crates/dbrover-driver-redshift/src/tests/exchanges/`, and the manual's *Not tried against
      AWS yet* shrinks.

## NoSQL track

Redis, MongoDB and the other most used non-SQL stores, in the same explorer, console and grid,
each in its own query language. Planned on 2026-10-29; N0a was built on 2026-10-30, after W7
landed, N0b and N1 the same day, N2 and N3 on 2026-10-31, and N4 on 2026-11-01.
The full plan, with the order, the groundwork, each milestone's layers and the decisions, is in
[NoSQL databases](nosql.md).

- **N0a — Groundwork: languages, safety and the explorer** (built, in four layers):
  - query languages beside SQL, each splitting, highlighting, completing and classifying its
    own commands;
  - safety levels, warnings and MCP permissions for every language, with a read-only login as
    the database's guard where there is no read-only session;
  - an explorer that pages through large levels, with the filter applied by the server.
- **N0b — Groundwork: documents** (built, in four layers):
  - [ADR 0006](adr/0006-documents-as-extended-json-text.md), documents as Extended JSON text;
  - a tree for any JSON value in the cell viewer, SQL engines' JSON columns first;
  - documents flattened into the grid's columns, with the whole document as a tree or JSON;
  - copying and exporting results of a language without SQL, documents included.
- **N1 — Redis, Valkey and Dragonfly** (built, in six layers): keys by pattern with
  `SCAN`, grouped by `:`; a viewer per type with TTL; a command console classified by the
  server's own command flags.
- **N2 — MongoDB** (built, in seven layers): databases and collections, `find` and `aggregate` in a subset of the shell's
  syntax, documents in the grid and tree, edits that keep each value's type.
- **N3 — Elasticsearch and OpenSearch** (built, in seven layers): indices and mappings, Dev Tools-style requests, hits as
  documents, the SQL endpoints as rows.
- **N4 — Cassandra and ScyllaDB** (built, in six layers): CQL as a dialect of
  `dbrover-sql`, keyspaces and tables, paged rows, collections in the tree, edits by primary
  key; ScyllaDB in every pull request's CI, Cassandra nightly.
- **N5 — DynamoDB** (built, in eight layers, 2026-11-01, ahead of C0): signing in through
  AWS's own credential chain with a profile and a region, PartiQL in the console, items as
  documents, tables and their indexes in the explorer, and a guard that asks before a statement
  reads a whole table. It brings C0's AWS sign-in and its first cost guard with it.

  **N5 demo note:** run `docker compose up -d --wait dynamodb`, then add a **DynamoDB** data
  source, **Sign in with** **Local emulator**, **Endpoint** `http://localhost:58000`. Create a
  table with the AWS CLI (`aws dynamodb create-table … --endpoint-url http://localhost:58000`),
  and it shows in the explorer with its keys and indexes; **Open data** reads it a page at a
  time. `SELECT * FROM "orders" WHERE status = 'open'` asks **Read all of orders?** before
  scanning; with `WHERE customer = 'c-1'` it runs at once. Change an attribute in the grid and
  it becomes an `UPDATE` by the item's key, keeping its type.
- **Later:** Neo4j after ER1.

## Object helpers track

Dialogs that write, show and run the SQL to create and change tables, indexes, views, schemas
and users, from a **New** submenu and object actions in the explorer. The full plan is in
[Creating and changing database objects](entity-helpers.md). E0 to E4 were built between
2026-10-26 and 2026-10-28, in #106 to #172.

- **E0 — Groundwork:** built on 2026-10-26, with E1, as one stack.
  - object specs and a DDL builder per dialect in `dbrover-sql`;
  - each dialect's capabilities;
  - a review-and-run panel that shows the SQL before anything runs;
  - `ApplyDdl` in one transaction where the engine allows it;
  - confirmations for destructive actions.

  **E0 demo note:** built, with E1, as one stack. Right-click a table → **Drop…** and the dialog
  names the table and what goes with it, then shows `DROP TABLE main.orders;`, highlighted,
  with **Execute**, **Open in console** and **Copy**. Nothing runs until **Execute**; a
  refusal shows the database's error under the SQL and keeps the dialog open, and success
  reloads the folder. On a data source coloured red, **Execute** waits until the table's name
  is typed; a careful one asks "Run on “shop”?" first; a read-only one greys **Execute** out
  and says why, leaving the console and **Copy**. Underneath: `dbrover_sql` describes objects
  as `TableSpec` and `IndexSpec`, turned into each dialect's DDL by pure functions with golden
  tests, quoting a name only when it has capitals, spaces or a word some dialect reserves; each
  dialect's `Capabilities` (transactional DDL, `CASCADE`, keys, index methods, in-place table
  changes, common types) sit next to its other facts and decide the menus; and
  `Command::ApplyDdl` runs on the explorer's connection, in one transaction on PostgreSQL,
  SQLite, SQL Server and DuckDB, one statement at a time on MySQL and ClickHouse, where
  `Event::DdlApplied` says how many stayed applied. Every statement goes into the history.
  `describe_table` now reports each column's type, nullability and default, on every engine.
  Covered by the builder's golden tests, engine tests of all-or-none, partial failure,
  read-only refusal and the history, and kittest tests of the panel in every safety level.
- **E1 — Tables and indexes:** built on 2026-10-26. New table (columns, keys, checks), Rename,
  Truncate, Drop, and Copy DDL, which also gives PostgreSQL tables their missing
  `CREATE TABLE`; New index and Drop index.

  **E1 demo note:** built. Right-click `main` → **New › Table…**, name it `shipments`, add
  `order_id integer`, untick its **Nullable**, and on **Foreign keys** point it at
  `main.orders (id)`: the SQL below grows as you type, and **Execute** creates the table and
  shows it in the reloaded tree. On the table, **New index…** picks columns in order, **Unique**
  and, on PostgreSQL and MySQL, a method; **Rename…**, **Truncate…** (`DELETE FROM` on SQLite)
  and **Drop…** (with `CASCADE` on PostgreSQL) do what they say; **Copy DDL** copies SQLite's,
  MySQL's, DuckDB's and ClickHouse's own `CREATE TABLE`, and on PostgreSQL one rebuilt from
  `describe_table` and the catalog's constraints, which recreates the table when run. ClickHouse
  tables get `ENGINE = MergeTree ORDER BY` their key and no index helpers; SQL Server has no
  Copy DDL yet. Covered by a round trip that builds two tables from one spec on every engine
  with a test server and compares `describe_table` with it, an engine test that runs
  PostgreSQL's copied DDL, and kittest tests that create a table with a foreign key, index,
  rename and drop through the dialogs and wait for the tree to show it.
- **E2 — Views and schemas:** built on 2026-10-26. New view and materialized view with the
  console's editor, Edit, Refresh, Rename, Drop; New schema and Drop schema.

  **E2 demo note:** built. Right-click `main` → **New › View…**, name it `shipped_orders` and
  type its query in an editor highlighted like a console's: the review panel shows
  `CREATE VIEW main.shipped_orders AS …`, and **Execute** puts it in the reloaded **views**
  folder. On the view, **Edit…** loads its definition and starts from the query in it, saved
  with `CREATE OR REPLACE VIEW`, `ALTER VIEW` on SQL Server, or, on SQLite and for
  materialized views, a drop and create in one transaction that the confirmation spells out;
  **Rename…** (not on SQLite, which can't), **Drop…** (with `CASCADE` on PostgreSQL) and
  **Copy DDL** do what they say. On PostgreSQL, **New › Materialized view…** can start `WITH
  NO DATA`, and **Refresh…** offers `CONCURRENTLY` once the view has a unique index. **New ›
  Schema…** sits on a PostgreSQL, SQL Server or DuckDB database (with an owner on the first
  two), and on a MySQL or ClickHouse data source, where it writes `CREATE DATABASE`; **Drop
  schema…** counts what the schema holds and drops it with `CASCADE` where the engine has it.
  SQL Server tables now have **Copy DDL**, rebuilt from `describe_table` and the constraints,
  whose definitions the driver writes from its catalog views. Covered by the builder's golden
  tests and `view_query` against each engine's definitions, engine round trips that create,
  edit (from the definition), rename and drop a view and create and drop a schema holding a
  table on every engine with a test server (MySQL's test user can't create databases), a
  PostgreSQL materialized view test, the copied DDL run again on PostgreSQL and SQL Server,
  and kittest tests that create, edit and drop a view on SQLite and a schema on DuckDB.
- **E3 — Users and roles (PostgreSQL):** built on 2026-10-27.
  - a Roles folder in the tree;
  - New user and New role, with passwords hashed into a SCRAM verifier on the client and
    redacted in the review panel, the history and the log;
  - Edit, Rename, Drop (with what the role owns, reassigned or dropped);
  - menus from `Capabilities::users`, so other engines can add theirs.

  **E3 demo note:** built. A PostgreSQL data source starts with a **roles** folder: each role
  says `login`, `superuser` and what it is a member of, PostgreSQL's `pg_` roles among the
  system objects, and **Copy DDL** copies its `CREATE ROLE` without the password. Right-click
  the data source or the folder → **New › User…**, name it `report_reader`, type its password
  twice, tick **Limit to** and pick `pg_read_all_data` under **Member of**: the review panel
  shows `CREATE ROLE report_reader WITH LOGIN CONNECTION LIMIT 10 IN ROLE pg_read_all_data
  PASSWORD '<redacted>'`, says the password was hashed here into a SCRAM-SHA-256 verifier, and
  greys out **Copy** and **Open in console**; **Execute** sends the verifier, never the
  password. **Edit…** loads the role and writes one `ALTER ROLE` for what changed plus `GRANT`
  and `REVOKE` for memberships, keeping the password unless a new one is typed or **Remove
  password** is ticked; **Rename…** writes `ALTER ROLE … RENAME TO`; **Drop…** counts what the
  role owns and holds privileges on, names the databases it owns and the members that lose
  it, and gives what it owns to another role (`REASSIGN OWNED`, then `DROP OWNED`) or drops
  it, in one transaction before `DROP ROLE`. The panel redacts the password with W4's
  `redact_secrets`, as the history and the log do. Menus come from `Capabilities::users`,
  so only PostgreSQL shows them. Covered by the builder's golden tests, a verifier checked
  against a reference SCRAM computation that reproduces RFC 7677's exchange, an engine round
  trip on the PostgreSQL test server that creates a group and a user, copies its DDL, logs
  in as it (and is refused with a wrong password), alters, renames and drops it with the
  table it owns given away, then searches the history for the password and the verifier;
  panel tests of the redaction; and an app test on the PostgreSQL server that creates, edits,
  renames and drops a user through the dialogs and finds no password or verifier anywhere in
  the history store.
- **E4 — Modify table:** built on 2026-10-28.
  - **Modify table…** opens the New table dialog filled from the live table, and writes the
    `ALTER TABLE` statements that turn it into the changed one, shown before they run;
  - renames tracked by the dialog's rows, never read as a drop and an add;
  - each dialect's own statements, and what it can't do refused in the dialog with the reason;
  - identity and auto-increment columns, kept by Modify table and written by Copy DDL;
  - SQLite's table rebuild last, in its own layer.

  **E4 demo note:** built. Right-click `orders` → **Modify table…**: the dialog loads the
  table, its keys and checks under their own names. Rename `status` to `state` and add
  `shipped_at text`, and the panel shows `ALTER TABLE main.orders RENAME COLUMN status TO
  state;` and `… ADD COLUMN shipped_at text;`; **Execute** keeps every row. Remove a row and
  the dialog says which column's values go. On PostgreSQL every change happens in place, with
  a **USING** field for a retyped column; MySQL restates a retyped column with `MODIFY
  COLUMN`; SQL Server drops and re-adds a column's named default around a change; DuckDB and
  ClickHouse refuse in the dialog what they can't do ("DuckDB can't add keys or checks to an
  existing table."). On SQLite, a new type rebuilds the table: a new table, the rows copied,
  the old one dropped and the new one renamed, its indexes and triggers created again, then
  columns renamed and dropped in place so SQLite rewrites the views and keys that name them,
  all in one transaction with foreign keys off and checked before committing. Copy DDL on
  PostgreSQL and SQL Server now keeps identity columns. Covered by golden tests per dialect,
  an engine round trip on every engine with a test server that alters a table with rows and
  loads it back, a SQLite rebuild test that keeps rows, an index, a trigger, a view and a
  cascading key, and kittest tests of the dialog on SQLite.

## MCP track

An MCP server, so AI assistants can browse and query DbRover's data sources, grouped into
projects with permissions per project. The full plan is in [MCP server](mcp-server.md).

- **P0 — Projects:**
  - data sources grouped into projects in `projects.toml`, shown as groups in the explorer;
  - useful without MCP.

  **P0 demo note:** built. In the explorer, right-click a data source → **Move to project ›** →
  **New project…**, type `Analytics`, and the data source sits under a foldable **Analytics**
  header, with the rest under **No project**. **Rename…** and **Delete…** are on the header's
  menu; deleting moves its data sources to No project and deletes none. Typing a project's
  name in the filter shows all its data sources. Restart the app and the grouping is still
  there: projects live in `projects.toml` (with the MCP defaults written out, and every project
  off for MCP), membership in an optional `project` id on each data source. A
  `data_sources.toml` from 0.2.0 loads unchanged. A project keeps the slug made from its first
  name through renames, so MCP client configurations won't break. Covered by store tests (the
  file format, slugs, broken files refused), engine tests (create, rename, move, delete,
  restart, a broken `projects.toml` never overwritten), a serde test of a 0.2.0 file, and a
  kittest UI test of the whole flow.
- **MCP1 — Read-only server:**
  - `dbrover mcp --project <slug>` over stdio, with catalog, describe, query and explain tools;
  - read-only transactions, row and time limits, and every call logged and recorded in the
    history.

  **MCP1 demo note:** built. In `projects.toml`, set `mcp_enabled = true` on a project, then add
  `dbrover mcp --project <slug>` to an MCP client (the manual's "Connecting an AI assistant"
  has the JSON). The assistant gets six read-only tools: `list_data_sources`, `list_objects`,
  `describe_table`, `get_definition`, `query` and `explain`. Ask it to describe a table and
  query it: rows come back as text cells, at most 500, with `truncated` when there were more.
  Ask it to run `WITH gone AS (DELETE FROM t RETURNING *) SELECT * FROM gone` and DbRover
  refuses it before sending; `SELECT f()` on a function that inserts is refused by the
  database's read-only transaction (SQLSTATE 25006). Both refusals are in
  `dbrover-mcp.YYYY-MM-DD.log`, and every statement sent is in the query history with `source =
  'mcp'`. Covered by the classifier's corpus per dialect, the history's two-process WAL test,
  `dbrover-mcp`'s stdio test (a real server process against SQLite, PostgreSQL, MySQL and
  MariaDB), and tests of the `mcp` subcommand on the real binary.

- **MCP2 — Permissions:**
  - an `execute` tool, gated by the project's `write`, `schema` and `admin` permissions, which
    fall back to global defaults that only read;
  - statements classified by the parser;
  - an optional separate MCP login per data source.

  **MCP2 demo note:** built. In `projects.toml`, give a project `[project.mcp] write = true` and
  restart its server. The assistant now also has `execute`, marked destructive. An `INSERT`
  goes through and is committed. A `CREATE TABLE` is refused, and `dbrover-mcp.YYYY-MM-DD.log`
  says `missing_permission="schema"`. Add `schema = true`, restart, and it goes through. Give
  the data source `mcp_login = { user = "…" }` for a role that may only `SELECT`, with its
  password in the keychain entry `<id>/mcp`. The same `INSERT` is then refused by the database
  (SQLSTATE 42501), though the project allows it. `schemas = ["public"]` hides and refuses
  other schemas. A batch whose second statement fails rolls back the first. Covered by the
  classifier's corpus per dialect (now with `CALL`, `COPY`, grants, settings and session
  killing), unit tests of the allow-list and of `execute`'s planning, and `dbrover-mcp`'s
  `permissions` test: a real server process against SQLite, PostgreSQL, MySQL and MariaDB,
  checking the exit criterion end to end.
- **MCP3 — In the app:** project settings, Copy MCP configuration, MCP statements marked in the
  history, and a manual chapter.

  **MCP3 demo note:** built. From a fresh install, add a data source, then right-click it →
  **Move to project › New project…**. Right-click the project → **Project settings…**, tick
  **Allow MCP clients to use this project**, and save. Turning on **Write** without an MCP
  login on a server data source shows the warning that only a dedicated login's grants are
  airtight. Set the login in the data source's dialog (**MCP login**, **MCP password**).
  **Copy MCP configuration** on the project copies the `mcpServers` entry with this machine's
  path to DbRover; paste it into the client, as the manual's "Connecting an AI assistant"
  chapter shows. **View › Settings… › MCP** edits the defaults every project starts from. The
  assistant's statements appear in the console's **History**, marked **MCP**, and the menu
  beside the search shows only them. Covered by kittest UI tests (project settings with the
  warning and Reset, the MCP defaults, the copied configuration, the history's marks and
  filter), engine tests of the new commands, and store tests of the history's source filter.

## Hackability track

Customisation without rebuilding DbRover, from files to commands to plugins. The full plan is in
[Hackability](hackability.md), and the decision in
[ADR 0005](adr/0005-customisation-files-commands-then-wasm.md).

- **H1 — Files:** `actions.toml` (SQL actions on tree nodes and grid selections, bindable in the
  keymap), `snippets.toml` and `theme.toml`, in layers:
  - **H1a — Reading the files:** `actions.toml`, `snippets.toml` and `theme.toml` sit next to
    `keymap.toml` and are read the way it is: at start-up, after `settings.toml`, and again on
    **Reload**, by the engine on its blocking pool. A missing file adds nothing; a file that
    isn't TOML is one problem. Each entry is checked on its own, so a broken one is skipped and
    listed and the rest still apply. The checks are pure functions in `dbrover-store` (the
    formats) and `dbrover-core` (SQL templates), with a unit test for every problem message.
    The status bar counts each file's problems next to `keymap.toml`'s, with the same link,
    and one window per file lists them with **Reload**. The five files share one reader and
    one engine loader, so `keymap.toml` and `settings.toml` lose their copies of it.
  - **H1b — Actions:** an action appears in the right-click menu of the explorer nodes and
    grid cells it applies to, for the drivers it lists. Choosing one fills in its SQL and
    opens it in a new console on the same data source, run at once unless `run = false`.
    - The run goes through the console's usual path: `:name` parameters are asked for, a
      `DELETE` without `WHERE` and a careful data source ask first, and a read-only one
      refuses changes. The history records the statements with a new source, **Action**,
      and the action's id.
    - `grid.selection` runs once for the selected cells; `grid.row` runs once per selected
      row, as one run.
    - Each action is a keymap id, `custom.<id>`, and a command in a new **Actions** menu,
      in egui's menu bar and in the macOS one, through `run_command`. From a key or the
      menu it acts on the focused console's selected cells, or on the explorer's selected
      node: clicking a node now selects it. A `custom.` id that `actions.toml` doesn't
      define is a keymap problem.
  - **H1c — View → Actions…:** every action with its id, what it applies to, its drivers,
    its shortcut and its SQL, the file's problems, **Reload** and **Create actions.toml**
    (a commented example, never over an existing file).
  - **H1d — Snippets:** completion lists the snippets whose trigger starts with the word
    being typed, for the console's driver, marked as snippets and ranked after exact name
    matches. Accepting one inserts its body with the first field selected; Tab and ⇧Tab move
    between fields in order and end at `$0`, and Esc or a click elsewhere leaves them.
  - **H1e — Theme overrides:** `theme.toml`'s `[light]` and `[dark]` tables override palette
    tokens for that theme, on top of the D2 palette, and the window's colours change on
    **Reload**. A token whose text falls below WCAG AA where it is drawn still applies and is
    listed, by the check the palette's own test runs. On macOS the accent colour still tints
    selection and focus, unless the file sets that theme's `primary` or `selection`.
  - **H1f — Manual:** a chapter on the three files, and this demo note.

  Changes to [Hackability](hackability.md) made while planning: `theme.toml` overrides each of
  the light and dark themes instead of picking a base and adding a fourth theme;
  `{data_source}` is a string literal, since it names nothing in the database; key-bound and
  menu actions act on the explorer's selected node, which the explorer didn't have.

  Tested with unit tests of the formats and templates (hostile names in every dialect's
  quoting among them), and kittest tests of each feature on SQLite with temporary config
  folders. No engine test server is needed.

  **H1 demo note:** built. Write `actions.toml` with **Row count** (`applies_to = ["table",
  "view"]`, `SELECT count(*) FROM {qualified_name}`) and **Last 100 rows** (`ORDER BY
  {column:created_at} DESC LIMIT 100`, `run = false`), and bind `"custom.row-count" =
  "cmd+shift+c"` in `keymap.toml`. Right-click a table called `it's; DROP TABLE orders; --`:
  **Row count** opens a console running `SELECT count(*) FROM "main"."it's; DROP TABLE orders;
  --"` and the history marks it **Action**. Click a table and press ⇧⌘C, or pick it from the new
  **Actions** menu (in the macOS menu bar too); **Last 100 rows** opens its SQL to edit. A
  `grid.row` action deletes the selected rows one statement each, and a `DELETE` without
  `WHERE` still asks **Run anyway?**. A typo (`applies_to = ["tabel"]`) shows **actions.toml: 1
  problem**; **View → Actions…** lists it, and every action with its keys and SQL; **Create
  actions.toml** writes the commented examples once. In `snippets.toml`, `trigger = "sel"`
  shows in completion after `SELECT`; Enter inserts it with `*` selected, Tab moves to the
  table, then the condition, then the end. `theme.toml` with `[light] primary = "#5b3fe0"`
  recolours selection and buttons on **Reload**; `[dark] text_weak = "#444444"` applies and
  lists each text it makes unreadable. Covered by the tests in
  [Testing](testing.md#actions-snippets-and-themes-h1).
- **H2 — Commands:** built (2026-10-28). An action in `actions.toml` runs a program instead of
  SQL, with no shell and never a secret, getting the grid's selection on stdin and sending its
  output to a viewer, a new console, the log or nowhere. In layers, one PR each:
  - **H2a — Plan:** this section, and the design points it settles in
    [Hackability](hackability.md#h2--commands).
  - **H2b — Reading command actions:** an action has either `sql` or `command`, never both.
    `command` is a list of arguments whose placeholders are checked like `sql`'s, plus the data
    source's own fields: `{host}`, `{port}`, `{user}` and `{file}`. `stdin` (`json`, `csv`,
    `tsv`, `none`), `output` (`viewer`, `console`, `log`, `none`) and `timeout` (`"30s"`) are
    read only with `command`, and `run` only with `sql`. A command can't be on `grid.row`, take
    `{values}`, or read stdin on anything but the grid, and SQL can't take the data source's
    fields: each is a problem with the file, with a unit test for every message. The checks are
    pure functions in `dbrover-core` (the template) and `dbrover-store` (the format and the rows
    a command reads, in each format). **View → Actions…** shows each command in full; until
    H2d they aren't offered in menus.
  - **H2c — Running programs:** a new engine command runs one: it fills the placeholders, with
    the data source's fields resolved as a connection resolves them, writes the selection to
    stdin, and reports its output in one event. It runs on tokio's process support, with a
    timeout, a stop, and output capped. Which commands the user has trusted is a new file the
    engine reads at start-up and adds to, and the engine refuses to run any other. Tested with
    a small program built from the engine crate itself, on every CI OS.
  - **H2d — Command actions in the app:** command actions are offered where SQL actions are,
    in the right-click menus, the Actions menu and the keymap. The first run of each asks
    first, showing the command in full. While one runs, the status bar says so with **Stop**,
    and ⌘. stops it. Its output goes where `output` says, and a failure opens a window with
    the exit code and stderr. **View → Actions…** says which commands are trusted. Tested with
    kittest UI tests of each output, against a scripted program runner instead of real
    processes.
  - **H2e — Manual:** the book's actions chapter, a troubleshooting entry for a program that
    isn't found, [Testing](testing.md), and the demo note.

  Decisions:

  - **Programs run on tokio's process support, not the blocking pool.** `tokio::process`
    waits on a program without holding a thread, and reads stdout and stderr while it writes
    stdin, so a program that writes before it has read everything can't deadlock against DbRover.
    It needs only tokio's `process` feature, no new crate.
  - **Stopping a program is dropping it.** The engine races each run against its timeout and a
    stop; whichever loses is dropped, and the child is spawned with `kill_on_drop`, so a timeout,
    **Stop**, ⌘. and quitting DbRover all kill it the same way. A command can't run past the
    engine.
  - **Only the program itself is killed.** Killing a whole process tree needs process groups on
    Unix and job objects on Windows, both through `unsafe` calls the workspace forbids. So a
    program that starts children of its own (`sh -c "sleep 100 &"`) may leave them running.
    DbRover stops reading the moment its own child is gone, so it never waits on them.
  - **Timeout:** 60 seconds unless the action sets `timeout`, written with a unit (`"500ms"`,
    `"30s"`, `"5m"`, `"1h"`). A program that opens a window or a terminal (`open -a Terminal`)
    returns at once, so the timeout only ever stops programs DbRover is waiting on.
  - **Output limits:** stdout is kept up to 4 MB, chosen rather than measured: far more than
    anyone reads in a viewer or a console, and little enough to hold in memory. Past it the
    program is stopped and what it wrote so far is shown with a note saying so. stderr is kept up to 64 KB and the rest discarded, since only an error
    message is wanted from it. Output is read as UTF-8, with invalid bytes replaced.
  - **A non-zero exit is a failure, whatever `output` says:** stdout is discarded and a window
    shows the exit code (or, on Unix, the signal) and stderr. A program that can't start, a
    placeholder nothing fills, a timeout and a stop are failures too, each said in words. With
    `output = "log"`, stderr goes to the log console on success as well.
  - **What a command gets:**
    - Its arguments, each placeholder filling exactly one, as raw text: no shell and no quoting,
      since none is needed. `{qualified_name}` is the name as the dialect's SQL writes it.
      `{database}` is the node's database, or the one the data source connects to.
    - DbRover's own environment, as any program started from it, plus `DBROVER_DATA_SOURCE`,
      `DBROVER_DRIVER`, `DBROVER_DATABASE`, `DBROVER_SCHEMA`, `DBROVER_TABLE` (each only when there is
      one) and `DBROVER_FORMAT`.
    - On stdin, the selected cells: the selected columns of the selected rows, as a JSON array
      of objects (the format of Export), CSV with a header line, or TSV as Copy writes it.
      Otherwise stdin is empty, so a program that reads it ends rather than waits.
    - It runs in the home folder: a Mac app started from the Finder has `/` as its folder,
      which no command expects.
  - **Never a secret.** No placeholder or variable holds a password, a token or an SSH secret.
    The data source's fields come from its saved settings with `${NAME}` variables resolved,
    which hold none; the engine's passwords are never consulted to build a command. An engine
    test runs a program that writes back everything it got, and searches it for a saved
    password.
  - **Trust.** The first run of each command shows it in full (the action, every argument as
    written, what goes on stdin, where output goes) and asks **Run** or **Cancel**. **Run**
    records the action's id, command and stdin in `trusted_commands.toml`. It lives in the data
    folder, not the config folder beside `actions.toml`, so a config folder synced from
    elsewhere or copied from a colleague brings no trust with it. A command whose definition
    changes, even by one argument, asks again. The engine checks the same list before it runs
    anything, so a UI bug can't skip the question. Shared and imported configuration (the data
    source export) carries no actions, and a test proves an export holding some imports none.
  - **Windows, macOS and Linux:**
    - Arguments are passed as a list everywhere. On Windows the standard library quotes each one
      for the program's own parser, and refuses arguments it can't pass safely to a `.bat` or
      `.cmd` file rather than letting `cmd.exe` read them.
    - On Windows a program is started without a console window (`CREATE_NO_WINDOW`), so a
      command doesn't flash one open.
    - A Mac app started from the Finder gets a short `PATH` (`/usr/bin:/bin:/usr/sbin:/sbin`)
      that lacks Homebrew's folders, so `jq` may not be found though the terminal finds it. A
      program that isn't found says so, names the `PATH` it was looked for in, and suggests its
      full path. DbRover doesn't add folders to `PATH` behind the user's back.
  - **Commands don't run on `grid.row`.** A command already gets every selected row on stdin,
    so running it once per row would only start more programs and leave nowhere to put several
    outputs. `{row.<column>}` is the first selected row's value, as in SQL.

  Changes to [Hackability](hackability.md) made while planning: programs run on tokio's
  process support rather than the blocking pool; the data source's fields as placeholders
  (`{host}`, `{port}`, `{user}`, `{file}`); trust is recorded by definition outside the config
  folder and asked on first run; `grid.row`, `{values}`, and stdin off the grid aren't for
  commands; the program runs in the home folder.

  Risks:

  - **A command running something unintended.** No shell, one argument per placeholder,
    commands only from the user's own file, each shown in full and trusted by its exact
    definition before it first runs, and checked again by the engine.
  - **A secret reaching a program.** No placeholder or variable holds one, and the engine test
    searches everything a program gets for a saved password.
  - **Runaway programs.** Each has a timeout, a stop and capped output; what can't be killed
    (a program's own children) is never waited on.
  - **Programs differ by OS.** The tests run a program built from the workspace, the same on
    all three CI systems, never `sh` or `cmd`; the manual's examples say which OS they are for.
  - **Slow or flaky tests.** Engine tests use timeouts of a second or less and a program that
    sleeps until killed, never one that sleeps for a fixed time. UI tests use a scripted runner,
    so they start no processes at all.

  **Exit:** I send selected rows to `jq` and see the result in the viewer; I open a data source
  in `pgcli`; a program that writes SQL opens its output in a console; a runaway command is
  stopped by its timeout and by ⌘.; a table named with a quote, a space and a semicolon reaches
  the command as one argument; no saved password reaches any command.

  **H2 demo note:** built. Add **Send rows to jq** to `actions.toml` (`applies_to =
  ["grid.selection"]`, `command = ["/opt/homebrew/bin/jq", "-r", ".[] | .email"]`, `stdin =
  "json"`). Open a table's data, select some emails, right-click and choose it: **Run a
  program?** shows the command as written, "the selected cells, as JSON", "shown in a window"
  and "1m". **Run** opens **Output of Send rows to jq** with one email a line; the next time it
  runs without asking, and **View → Actions…** says **Trusted: runs without asking**. Change
  `-r` to `-c` and **Reload**: it asks again. Written as plain `jq`, a Mac app opened from the
  Finder says "jq was not found in DbRover's PATH (/usr/bin:/bin:/usr/sbin:/sbin)". **Dump to
  SQL** (`pg_dump --table={qualified_name} …`, `output = "console"`) on a table opens the dump in
  a new console, unrun. A command on a table called `it's; DROP TABLE orders; --` gets it as one
  argument. A `["sleep", "600"]` action shows **Running Sleep…** with **Stop** in the status bar;
  Stop or ⌘. ends it with **Sleep stopped**, and `timeout = "2s"` opens **Sleep failed**:
  "stopped after 2s without finishing". `["false"]` opens a window with "false failed (exit
  status: 1)". The `pgcli` example opens in a terminal that takes a command (`gnome-terminal --`
  on Linux, `alacritty -e` or `kitty` on a Mac); Terminal.app can't be given one. Covered by the
  tests in [Testing](testing.md#command-actions-h2): the engine's run real processes, the app's a
  scripted runner. The programs this note names (`jq`, `pg_dump`, `sleep`, `false`, the
  terminals) were not run by hand in the app for it.
- **H3 — WebAssembly plugins (later):** sandboxed and capability-based, over the same extension
  points, started once at least three real needs outgrow H1 and H2.
- **H4 — Settings folders (M):** built; designed on 2026-11-01 in
  [Settings folders](settings-folders.md).
  `~/.config/dbrover` is the settings folder on every platform, and the settings folder can be
  one the user chooses.
  - **Defaults:** settings in `~/.config/dbrover` and the machine's own files (`app.ron`,
    logs, trust) in `~/.local/share/dbrover`, on macOS, Linux (where nothing moves, and the XDG
    variables still count) and Windows (under `%USERPROFILE%`).
  - **Moving installs:** the rename's copy, generalised to a list of previous installs:
    DbRover's platform folders, then dbdesk's. A one-folder install (macOS) is split while it is
    copied, so `trusted_commands.toml` never lands in the settings folder.
  - **Choosing:** `--config-dir`, then `DBROVER_CONFIG_DIR`, then **Settings › Files**, whose
    choice is kept in the data folder, per machine. A folder with DbRover's files is used as it
    is; an empty one gets a copy or nothing; any other is refused. The copy runs at the next
    start through the migration's code, and a missing chosen folder falls back to the default
    for that session.
  - **MCP:** `dbrover mcp` resolves the folder the same way, so a choice in Settings needs no
    change to clients; Copy MCP configuration adds `--config-dir` only for a folder from the
    flag or the variable.
  - **H4a — The plan:** the design and this entry.
  - **H4b — `~/.config/dbrover` everywhere:** the defaults and the migration, with tests.
  - **H4c — Where the folder comes from:** `settings_folder.toml`, the order, the pending copy
    and the folder checks, in the store.
  - **H4d — The flag and the variable:** in the app and `dbrover mcp`, the missing-folder
    window, and Copy MCP configuration.
  - **H4e — Settings › Files:** the row, **Choose…**, **Use the default folder** and the
    restart.
  - **H4f — Manual and docs,** and the demo note. The release-notes paragraph comes with the
    release PR that ships H4.

  **Exit:** on macOS, an install from 0.20 starts with everything it had, read from
  `~/.config/dbrover`; choosing an empty synced folder and restarting copies the settings
  there, and an MCP client configured before the switch serves the project from it.

  **H4 demo note:** built. A macOS install that kept its files in
  `~/Library/Application Support/dbrover` starts with them in `~/.config/dbrover`, and its
  window layout and trusted commands in `~/.local/share/dbrover`; the window says where they
  came from, and the old folder has a note in it. **View › Settings… › Files** shows the folder
  and where it came from. **Choose…** an empty folder, keep **Copy my settings there**, click
  **Restart DbRover**: DbRover quits, starts again, and reads everything from the new folder,
  which `settings_folder.toml` in the data folder names. A folder with another install's files
  is used as it is, and `~/Documents` is refused. Unmount the folder's drive and DbRover starts on
  the default folder and says why; `dbrover mcp` stops with the folder's name instead.
  `dbrover --config-dir ~/work/dbrover` and `DBROVER_CONFIG_DIR` set the folder for one start,
  lock the Files page, and add `--config-dir` to Copy MCP configuration. Covered by migration
  tests of every previous layout against temporary folders, store tests of the order, the
  choice file, the pending copy and the folder checks, app tests of the start-up decisions and
  the Files page, and the `mcp_subcommand` test running the real binary with the flag, the
  variable, a saved choice and a missing folder. The relaunch and the copy at the next start
  were not run by hand in the app for this note.

## Well-rounded track

The gaps that keep DbRover from being an everyday tool. The full plan is in
[A well-rounded app](well-rounded.md).

- **W1 — Portable configuration:**
  - export and import data sources and projects, with no secrets, and a preview that matches
    entries by id;
  - paths that travel, and `${VARIABLE}` placeholders;
  - a password prompt on first connect.

  **W1 demo note:** built. **File › Export data sources…**, tick a project (its data sources
  follow), **Export…**: the TOML file has `format_version = 1`, the projects with their MCP
  settings, and `[[data_source]]` tables in `data_sources.toml`'s format, with no password,
  token or command. A SQLite file next to the export is written relative to it, one in the home
  folder as `~/…`. On another machine, **File › Import data sources…** shows each project and
  data source as new, unchanged, or what differs (`Host: localhost → db.internal`), flags files
  that machine doesn't have, and offers Import/Update, Skip, or Import as a copy per entry;
  projects match by id, then by slug. Import, then expand a data source: it asks for its
  password once, with **Save to keychain** ticked (a locked keychain asks too, and the password
  is kept for the session). Import the same file again and everything is unchanged and nothing
  is written. A data source with host `${PGHOST}` connects wherever that is set; the dialog
  shows what each placeholder resolves to, and an unset one stops the connection naming the
  setting. Covered by core tests of placeholders, store tests of the format, paths and preview,
  engine tests of a round trip between two engines, a re-import that changes no file, a search
  of an export of every kind of data source for every saved password, the password prompt (a
  real PostgreSQL connection included), and kittest tests of the prompt, the export and the
  import preview.
- **W2 — Safety per data source:** Normal, Careful (confirm every change) and Read-only
  (enforced as for MCP).

  **W2 demo note:** built. In the data source dialog, pick **Red** and it suggests **Careful**
  (**Make it careful**); the level is saved as `safety = "careful"` and travels in exports. Open
  a console on it: the toolbar shows **Careful**, the console starts in **Manual commit**, and
  an `UPDATE` asks *Run on "production"?* first; editing a cell and pressing **Submit** asks
  *Apply edits to "production"?*. Make it **Read-only**: an `INSERT` or `CREATE TABLE` is
  refused before it is sent (*Refused: this statement changes data, and "production" is
  read-only.*), `SELECT f()` on a PostgreSQL function that inserts fails with the database's
  read-only transaction error, rows still page in 500s, and the grid isn't editable. The
  statement check and the read-only modes moved from `dbrover-mcp` to `dbrover_engine::read_only`,
  which the MCP server and consoles now share. SQL Server, DuckDB and ClickHouse have no
  read-only mode DbRover uses yet, so only the check applies there, and the dialog says so. Covered by engine tests (SQLite refusals and
  edits; PostgreSQL `INSERT`, `CREATE TABLE`, a write inside a function, and paging inside the
  read-only transaction), the read-only module's tests, hazard dialog tests, and kittest tests
  of a careful grid edit, a read-only refusal and red suggesting Careful.
- **W3 — Connections you can rely on:** SSH tunnels with `russh`, and noticing and reconnecting
  dropped connections.

  **W3 demo note:** built. Edit a PostgreSQL data source, tick **Connect through an SSH
  server**, and give the bastion's host, user and **Key file** (or the agent, or a password):
  the first connection shows the server's SHA-256 fingerprint and asks; **Trust and connect**
  adds it to `~/.ssh/known_hosts` and the explorer lists the databases behind the bastion. An
  encrypted key asks for its passphrase once, **Save to keychain** ticked, under `<id>/ssh`. Put
  another key on that host's line of `known_hosts` and connecting is refused, naming the line to
  remove. MySQL and MariaDB, SQL Server and ClickHouse connect the same way, and TLS through
  the tunnel still checks the server's own name. A data source's explorer and consoles share
  one tunnel, closed with the last of them; `dbrover mcp` uses its own. Then run
  `SELECT pg_terminate_backend(pid)` on a console's session from elsewhere, and run again in
  that console: the statement fails, the toolbar says **Disconnected: its transaction,
  temporary tables and session settings are gone** with **Reconnect**, and nothing runs until
  you click it. A connection idle for a minute is pinged first, so a lost explorer reconnects
  as you expand the next node. The SSH client is `russh` 0.64 on `ring` (no OpenSSL or
  aws-lc), in a new `dbrover-ssh` crate with its own `known_hosts` reader (patterns, hashed
  names, `@revoked`). Covered by `dbrover-ssh` tests against an OpenSSH container in
  `docker-compose.yml` (key, encrypted key, password, unknown, changed and revoked host keys, a
  refused forward), engine tests through it (sharing, the prompts, the host-key trust), driver
  tests of each engine through a forwarded port and of a session the server ended, engine
  tests of lost explorers and consoles in a scratch database, and kittest tests of the SSH
  fields, the host-key prompt and Reconnect.
- **W4 — History as an audit trail:** designed in [History as an audit trail](history-audit.md),
  in layers:
  - **W4a:** where each statement came from (console, grid edit, object helper, import,
    export, or MCP with the client's name), migrated forward from existing rows, and a filter
    by it;
  - **W4b:** passwords and connection strings redacted before they reach the file, with a test
    that reads the file's bytes;
  - **W4c:** grid edits with the values they replaced, keyed by the row's primary key, and the
    statement that would put them back;
  - **W4d:** a search across data sources, by text, kind and time, on indexes;
  - **W4e:** retention by age and per data source, pruned in short batches beside other
    processes;
  - **W4f:** export of a search as CSV or JSON.

  **W4 demo note:** built. Edit a customer's country in the grid and **Submit**, then open
  **History**: the `UPDATE` is tagged **Grid**; click it and the details say *Submitted from
  the grid, on main.customers*, *Changed the row where id = 3*, country **Before** `ES`
  **After** `PT`, and **To put it back** `UPDATE "main"."customers" SET "country" = 'ES' WHERE
  "id" = '3'`, which **Insert into console** puts in the console to review and run. Each entry
  is tagged **Console**, **Grid**, **Object** (the explorer's helpers), **Import** (one entry
  per CSV file, with the file on hover), **Export** or **MCP** (the client's name, from its
  `initialize`, on hover); rows from before W4 read as **DbRover**. Pick **Every data source**
  and **MCP clients**: an assistant's statements on any data source show, each named, a removed
  data source as *Removed data source*; **Last hour** narrows them. `CREATE ROLE app PASSWORD
  's3cret'` (or `IDENTIFIED BY`, `CREATE SECRET`, `password=` in a connection string) is stored
  and logged as `'<redacted>'`. **Export history › As JSON…** writes every match, without the
  500-row limit. In **View › Settings…**, **Keep statements for: a year** saves
  `[history] max_age_days = 365` and deletes older statements at once, in 2,000-row
  transactions, and again at every start. The file is migrated to schema version 2 (`origin`,
  `detail`, `changes` and two indexes; old rows untouched, `source` still `app`/`mcp` for an
  older DbRover sharing the file). Full-text search was measured and left out: on a million
  statements FTS5 doubled the file and took 10 s to build under the write lock. Covered by store
  tests (migrations from 0.2.0 and pre-W4 files, two processes writing and migrating, pruning
  while another process writes, every search filter and its query plan, the secrets guard
  reading the file's bytes, export), engine tests on SQLite (each recorder's provenance, a grid
  edit's change, secrets, retention at start-up and on save, export), the MCP stdio test (the
  client's name), and kittest tests of the tags and filter, a grid edit's details and revert,
  every data source and a period, the retention setting, and the export.
- **W5 — Power in the grid:** designed in [Power in the grid](grid-power.md), in layers:
  - **W5a:** insert and delete rows, submitted with cell edits all or none, and recorded in the
    history;
  - **W5b:** follow a foreign key from a cell to its row, and from a row to the rows that point
    at it;
  - **W5c:** sort and filter in the database, by wrapping the statement;
  - **W5d:** export every row, streamed to the file;
  - **W5e:** import a CSV into a table, with a column mapping and a preview.

  **W5 demo note:** built. Open data on `customers` and **Add row**: a `+` row shows `DEFAULT`
  or `NULL` per column; type a name, change a cell in another row, right-click a third and
  **Delete row** (struck through, **Restore row** undoes it). The toolbar says *1 changed cell ·
  1 new row · 1 deleted row*; **Submit** sends the `DELETE`, the `UPDATE` and the `INSERT`, in
  that order, all or none, and runs the query again to show the new row's generated id. A
  duplicate key rolls everything back and says *New row 1: …*; a careful data source first asks
  *this inserts 1 row, updates 1 edited row and deletes 1 row*; every statement is in the
  history. In `orders`, `customer_id` values are underlined: ⌘-click one, or **Open customers
  row**, and a new console selects that customer; there, **Referencing rows ›
  orders.customer_id** opens their orders. Tick **In the database** and click a header: the
  query runs again as `SELECT * FROM (…) AS dbrover_rows ORDER BY 2 DESC`, covering rows that
  weren't loaded, and Enter in **Filter every row** adds a `WHERE` with the same meaning as the
  grid's filter; the rows stay editable. **Export › All rows as CSV…** on a 100,000-row result
  writes every row a page at a time (*Exporting… 52000 rows*, **Cancel export** leaves no
  file). **Import CSV…** on a table maps a file's columns by header name, previews 20 rows,
  warns *Line 4, id: “A-11” isn't a whole number*, and imports in 500-row `INSERT`s in one
  transaction; a duplicate key on line 703 rolls it all back and says so. The statements are
  built by `dbrover_sql` (`RowSql`, `arrange`), table descriptions carry foreign keys both ways
  on every driver (none on ClickHouse), the store has a streaming `ExportWriter` and an RFC 4180
  `CsvReader`, and the DuckDB driver now shares one database per file between connections, so
  the explorer's changes show in open consoles. Covered by `dbrover_sql` golden tests per
  dialect, store tests of the writer and reader, engine tests on SQLite, DuckDB, PostgreSQL,
  MySQL, MariaDB and SQL Server (ClickHouse too for the wrapper and the export) in
  `tests/grid`, a DuckDB driver test of two connections to one file, and kittest tests of each
  feature on SQLite.
- **W6 — Files and parameters:** open and save `.sql` files, `:name` parameters, find and
  replace, in layers:
  - **W6a — `.sql` files:**
    - **File › Open…** (⌘O), **Open recent ›** (the last ten, with **Clear**), **Save** (⌘S)
      and **Save as…** (⇧⌘S), and a `.sql` file dropped on the window. A file opens in a
      console on the data source it was last opened on; the first time, a small dialog asks
      which, starting from the focused console's.
    - A console bound to a file is titled with the file's name, with `•` while it has unsaved
      changes, and the path on hover. It is saved only when asked: closing it with unsaved
      changes asks **Save**, **Don't save** or **Cancel**, and so does quitting.
    - Consoles in the config folder keep saving themselves. **Save** on one asks where (as
      **Save as…**), binds the console to that file, and removes its copy in the config
      folder.
    - The file is looked at every two seconds and when the window regains focus. Changed on
      disk with no unsaved edits, it reloads; with unsaved edits, the console says so and
      offers **Reload** or **Keep mine**. A deleted file says so too, and **Save** writes it
      again.
    - Open file tabs are restored at the next launch: the dock layout already keeps the tab,
      and the app's saved state (`app.ron`) keeps which file it shows and the recent files.
    - `dbrover report.sql` opens the file; the app ignores other arguments as it does now.
      Finder's **Open With** needs a document type in the macOS bundle and Apple Events, and
      is left as a follow-up.
    - Reading and writing go through the engine (`Command::OpenSqlFile`, `SaveSqlFile`,
      `CheckSqlFiles`), as every other file does, so the UI never waits on the disk. Files are
      UTF-8; another encoding is refused with a message rather than mangled. Saves are atomic.
  - **W6b — Finding `:name` parameters:** `dbrover_sql::parameters` finds `:name` (a letter
    or `_`, then letters, digits and `_`) outside strings, comments and quoted identifiers,
    with the lexer that highlights. It skips PostgreSQL and DuckDB casts (`::int`), `:=`
    assignments, array slices (`a[1:n]`), DuckDB's and ClickHouse's `{…}` (struct and map
    literals, ClickHouse's own `{name:Type}` parameters), labels (`name:`), and a colon
    written right after a name, number, string or closing bracket. Golden tests: one corpus
    file per dialect, each statement preceded by the parameters it must find.
  - **W6c — Binding parameters:** `Command::Execute` and the export of every row carry the
    run's values (text or `NULL`).
    - SQLite (`?1`), DuckDB (`$1`), MySQL and MariaDB (`?`), and SQL Server (`@P1`, through
      `sp_executesql`) get real bound parameters, through a new `Connection::execute_bound`.
      Values are bound as text, which each database converts as it would a string.
    - PostgreSQL and ClickHouse get the value as a string literal, quoted as the grid's edits
      are. PostgreSQL runs consoles over the simple query protocol, which returns every value
      as `psql` prints it but has no parameters; binding would need the extended protocol and
      decoding every type from binary. PostgreSQL types an untyped `'…'` literal from its
      context exactly as it types an untyped parameter. ClickHouse's parameters need a type in
      the placeholder, and a `String` one doesn't compare with numbers, where a literal
      converts.
    - **Explain** always uses literals, since SQL Server's plan settings and `sp_executesql`
      don't mix.
    - The read-only check and the transaction rules look at the statement with literals, so
      they see what runs. Error positions are mapped back to the text as typed.
    - The history records the statement as typed, followed by a comment with its values
      (`-- :since = '2026-01-01'`), so W4's history schema is left alone.
    - Engine tests bind a text value, a number compared with a number column, a repeated
      parameter and `NULL` on every engine with a test server.
  - **W6d — The parameters dialog:** a run whose statements have parameters asks for their
    values first, in their order, each with a **NULL** switch, filled in with what that
    console used last. **Run** goes on to the usual confirmations. Running a statement again
    without typing (rows reloaded after an insert, sorting in the database, exporting every
    row) reuses those values without asking.
  - **W6e — Find and replace:** a bar above the editor, ⌘F to find and ⌥⌘F to replace, ⌘G
    and ⇧⌘G (or Enter and ⇧Enter in the field) for the next and previous match, Esc to
    close; **Match case**, **Whole word** and **Regex**, with `$1` in the replacement;
    **Replace** and **Replace all** (one undo step); every match highlighted, the current one
    more strongly, and *3 of 12*. An invalid regular expression says why. The `regex` crate
    is already in the dependency tree through MySQL's and DuckDB's crates. Every shortcut is
    in `keymap.toml` like the console's others.
  - **W6f — Manual:** a chapter on files, parameters and find and replace, and this demo
    note.

  Tested with `dbrover_sql` golden tests per dialect, store and engine tests of the files
  (temporary folders), engine tests binding parameters on every engine with a test server,
  unit tests of the find logic, and kittest tests of each feature on SQLite with temporary
  files. New engine tests reuse W5's `test_sources`, so they add a few seconds per server.

  **W6 demo note:** built. **File › Open…** a `report.sql` from a project: with one data source
  it opens at once, otherwise a dialog asks which (and remembers it under **Open recent**). Type,
  and the tab reads `report.sql •`; ⌘S writes it and the dot goes. Edit the file in another
  editor and the console follows it within two seconds; edit both and the console says *changed
  on disk* with **Reload** and **Keep mine**. Close the tab, or quit, with unsaved changes and
  DbRover asks **Save**, **Don't save** or **Cancel**; a failed save keeps the tab. **Save as…**
  on an ordinary console moves it to a file and removes its copy in `consoles/`. Restart, and
  the file's tab is back; `dbrover other.sql` opens another. Run `SELECT * FROM orders WHERE
  placed_at >= :since AND status = :status`: **Parameter values** asks for both, with **NULL**
  switches, and next time starts from what you typed. SQLite, DuckDB, MySQL, MariaDB and SQL
  Server bind the values (`Connection::execute_bound`); PostgreSQL and ClickHouse get quoted
  literals; casts, `:=`, labels, slices and ClickHouse's `{id:UInt64}` are left alone. The
  history keeps `… :since` with `-- :since = '2026-01-01'` under it. ⌘F finds as you type
  (*1 of 2*), with **Aa**, **W** and **.\***; ⌥⌘F adds the replace field, and **Replace all**
  replaces every match in one undo step. Covered by the tests above; the engine tests ran on
  every server of the compose file.
- **W7 — Exports:** built (2026-10-30). Rows out in the formats people use, from everywhere
  rows are, designed in [Exports and your own formats](exports.md). In layers, one PR each:
  - **W7a — Plan:** this entry and the design.
  - **W7b — Text formats** (built): a `dbrover-export` crate with one `TextFormat` trait (a header, each
    row, a footer, to any writer) for files, the clipboard and MCP alike; CSV with options
    (separator, quoting, header, `NULL` text, line ending, a BOM) and a **CSV for Excel** preset,
    TSV, Markdown, JSON, JSON Lines and HTML; each column's kind from its declared type.
  - **W7c — SQL statements** (built): `INSERT` (to the result's table or one named, up to 1,000 rows a
    statement) and `UPDATE` (for rows the grid could edit), built by `RowSql`.
  - **W7d — Excel** (built): `.xlsx` with `rust_xlsxwriter` in constant memory, cells typed from declared
    types or, without one, from the text (leading zeros, long ids and offsets stay text), a frozen
    header with an autofilter, a new sheet past a million rows.
  - **W7e — Parquet** (built): written by an in-memory DuckDB that spills to disk, each column given the
    narrowest type all its values fit.
  - **W7f — The export dialog** (built): loaded or all rows, the format, its options and a preview, the
    last choices remembered in `app.ron`.
  - **W7g — Copy as** (built): every text format from the cell menu and the Edit menu, **Copy with
    headers** (⇧⌘C), and **Copy row** quoting as **Copy selection** does.
  - **W7h — The explorer and Run to file** (built): **Export data…** on tables and views, streamed on the
    explorer's connection; **Run to file…** (⌥⌘↵) writes a statement's rows without loading the
    grid.
  - **W7i — MCP** (built): the `query` tool's `format` (`json`, `csv`, `markdown`, `jsonl`), as text
    within the row limit; MCP clients write no files.
  - **W7j — Manual** (built): a chapter on exporting and copying, and this demo note.

  Decisions, risks and tests are in [the design](exports.md#decisions). In short: values are
  never reformatted, only typed where the format has types; the BOM is off for CSV and on in the
  Excel preset; Parquet comes from DuckDB rather than new crates; rich HTML on the clipboard is
  left for later.

  **Exit:** a PostgreSQL query's every row opens in Excel with numbers that sum, dates that sort
  and a zip code's leading zero kept; **CSV for Excel** keeps its accents; a selection pastes into
  a pull request as Markdown and into a SQLite console as `INSERT`s that run; **Export data…**
  writes a ten-million-row table to Parquet without DbRover's memory growing; **Run to file…**
  never loads the grid; an assistant gets rows as CSV over MCP.

  **W7 demo note:** built. Run a query, click **Export…**: the dialog offers loaded or all rows,
  every format with CSV for Excel among them, each format's options and a preview of the file's
  first lines (for Excel and Parquet, what each column becomes), and opens next time on what you
  chose. Excel writes a typed workbook with a frozen, filtered header, `007` and
  `9007199254740993` kept as text, `9.50` a number and `2024-01-31` a date, and goes on in
  *Rows 2* past a sheet's rows; Parquet types each column by what its values keep (`BIGINT`,
  `DECIMAL(23,3)`, `DATE`, a zip code as `VARCHAR`). **SQL INSERT** and **UPDATE** write to the
  table the grid edits; for a join, INSERT asks for a table. Select cells, right-click, **Copy as
  › Markdown**, and paste a table; ⇧⌘C copies with headers. **Export data…** on a table writes
  every row from the explorer, counting them in the dialog; **Run to file…** (⌥⌘↵) runs `SELECT
  … WHERE id >= :min` into a JSON Lines file after asking for `:min`, without loading the grid.
  Over MCP, `query` with `"format": "csv"` answers with CSV text. Covered by golden tests of every
  format, `calamine` and DuckDB reading files back, engine tests on every server of the compose
  file and kittest tests on SQLite. Still to try by eye: opening the files in Excel itself, and
  watching DbRover's memory while it writes a ten-million-row table to Parquet.
- **W8 — Your own export formats:** built (2026-11-01). `exports.toml`, beside
  `actions.toml` and read like it, defines formats of the user's own, which appear in the export
  dialog and **Copy as ›**. Designed in
  [Exports and your own formats](exports.md#w8--your-own-formats). In layers, one PR each:
  - **W8a — Plan:** this entry and the design's W8 section.
  - **W8b — Reading the file, and presets** (built): named presets of the built-in formats with
    their options, checked entry by entry; an **Exports** page in Settings (**View →
    Exports…**) with **Reload** and **Create exports.toml**; `export.<id>` in the keymap.
  - **W8c — Templates** (built): a header, a row and a footer in MiniJinja, behind a small
    `TemplateEngine` interface, rendered a row at a time, with no file access and fuel and
    output limits on every render.
  - **W8d — Programs** (built): the rows as JSON Lines on stdin, stdout straight into the file,
    trusted as H2's commands are, stopped when they make no progress or on **Cancel**.
  - **W8e — Manual** (built): a chapter on `exports.toml`, and this demo note.

  No grouping, totals or charts: those are SQL's job, or a program's. The design also notes what
  W8 keeps for a later look at reports: declared columns, a replaceable template engine,
  streaming and explicit limits.

  **Exit:** a semicolon CSV preset, a Confluence table template and a PDF program each appear in
  the export dialog and where they apply in **Copy as ›**; an endless template loop stops with a
  problem naming the row; the program asks once before it first runs and writes every row of a
  table larger than a page.

  **W8 demo note:** built. **View → Exports…**, **Create exports.toml**, uncomment the
  semicolon preset and the Confluence template, and add a program, then **Reload**: the page
  lists three formats, with what each changes or runs. Run a query and click **Export…**: the
  three are tiles after **SQL UPDATE**. The preset shows its options as set. The template
  previews `|| id || customer ||` with a line a row, and a typo such as `{{ recrod.id }}` shows
  *row 1: the row template, line 1: undefined value* in the preview instead. **Export…** with the
  program asks **Run a program?** with its command in full, then writes the file, and doesn't ask
  next time; `trusted_commands.toml` has `export = "pdf-report"`. Right-click a cell: **Copy as ›**
  lists the preset and the template, and the program once it has `text = true`; bind one as
  `"export.confluence" = "cmd+alt+c"` in `keymap.toml`. A template with
  `{% for i in range(100000) %}{% for j in range(100000) %}{% endfor %}{% endfor %}` stops
  with *it took too many steps for one row*. Covered by store and `dbrover-export` tests, engine
  tests that run `dbrover-test-program` on SQLite (1,200 rows through a program, a failure, a
  program that stops reading), and kittest tests of the page, the dialog, the question and
  **Copy as**. Departures from the plan, each in its PR: templates in files of their own were
  left for later; Jinja's last line break is kept and its booleans print as `True`/`False`; the
  list is a Settings page rather than a window. Still to try by eye: a real PDF program, and
  MiniJinja's weight in the download.

Also planned, from the gaps in [the comparison](comparison.md#gaps-worth-closing-soon), in
this order. Not scheduled yet; each is sized there (**S** a pull request or two, **M** a stack of
three to five, **L** a track of its own).

- **W9 — A password command (S):** a data source can get its password by running a command
  instead of from the keychain, so short-lived tokens work today: `aws rds
  generate-db-auth-token`, `gcloud sql generate-login-token`, `az account get-access-token`,
  `op read`, `vault kv get`.
  - The data source dialog gets **Password from a command**, with the command and its
    arguments as a list (no shell), and `{host}`, `{port}`, `{user}` and `{database}` filled in
    from the data source.
  - It runs on H2's command machinery: the first run shows the command in full and asks, trust
    is recorded by its exact definition in `trusted_commands.toml`, it has a timeout and its
    output is capped. Its standard output, trimmed, is the password; it is never written to
    disk, the log or the history.
  - It runs again on every connection, so a token that expires after fifteen minutes is fresh
    each time; reconnecting (W3) gets a new one.
  - C0's built-in cloud sign-in stays the long-term answer; this covers the time until then and
    every secret store DbRover will never know.

  **Exit:** a data source whose password command is `["printf", "dbrover"]` connects to the
  PostgreSQL test server after one trust prompt and without it the second time; a command that
  fails shows its exit code and standard error instead of connecting.

  **W9 demo note:** built in #252 and #253. New PostgreSQL data source, tick **Password from a
  command**, and write `printf` and `dbrover` on two lines of **Password command**. Connecting
  asks **Run this command for a password?** with the command in full; **Run and connect**
  connects, and the next connection doesn't ask. `trusted_commands.toml` then has an entry with
  the data source's id beside the command actions'; edit one argument and it asks again. A
  command that fails stops with *could not get the password: … failed (exit status: 3): …*
  and its stderr. Departures from the plan: the dialog's **Test connection** runs the command
  it shows without asking (and records nothing), and `dbrover mcp` runs a password command only
  once it is trusted in the app, since it can't ask; an MCP login keeps its own saved password.
  The timeout is 60 s, as a command action's default, so `op` or a browser sign-in can wait for
  the user. Covered by engine tests (the exit on the PostgreSQL test server, a fresh
  password on every connection, through an SSH tunnel, a failing command, the dialog's test),
  store tests of the trust file and the export, and a kittest test of the dialog and the
  prompt.
- **W10 — A visual explain plan (M):** built; designed on 2026-10-31 in
  [A well-rounded app](well-rounded.md#w10--a-visual-explain-plan). The plan of the statement at
  the cursor as a tree of steps, each with its estimated cost and rows and, after **Explain
  analyse**, the actual rows and time, the costliest steps highlighted.
  - PostgreSQL first, from `EXPLAIN (FORMAT JSON)`; then MySQL's `EXPLAIN FORMAT=JSON` and SQL
    Server's XML showplan. Each format is parsed into one plan type, which the view draws.
  - **Explain analyse** runs the statement, so on a careful data source it asks first, and on a
    read-only one it runs inside the read-only transaction.
  - The text plan stays one click away, and both can be copied.
  - **W10a — The plan type and PostgreSQL:** a new crate, `dbrover-plan`, holds one plan type,
    weighs its steps and writes the text plan; PostgreSQL's JSON is parsed into it, tested with
    plans recorded from the test server.
  - **W10b — The plan view:** ⌥⌘E draws the plan as a tree with the costliest step
    highlighted, **Tree** and **Text** switch views, **Copy text** and **Copy JSON** copy them.
  - **W10c — Explain analyse** (⌥⇧⌘E): actual rows, loops and time beside each estimate, and
    estimates ten times off flagged; it runs as **Run** would, asking first on a careful data
    source and inside the read-only transaction on a read-only one.
  - **W10d — MySQL and MariaDB:** MySQL 8.3 and later through `explain_json_format_version =
    2`, switched on around the statement; the older `query_block` format for MySQL 8.0 and
    MariaDB, with MariaDB's `ANALYZE FORMAT=JSON`.
  - **W10e — SQL Server:** the XML showplan, estimated (`SHOWPLAN_XML`) and actual
    (`STATISTICS XML`).
  - **W10f — Manual:** a chapter on reading plans, and this demo note.

  **W10 demo note:** built in #291, #294, #296, #302 and #303, with the manual chapter
  [Reading query plans](../book/src/explain-plans.md). On the PostgreSQL test server, type a
  join of `orders` and `customers` and press ⌥⌘E: the results panel shows the plan as a tree,
  each step with its share of the plan as a bar, its estimated cost and rows, and the costliest
  step tinted and marked **Costliest** (`Seq Scan on orders o` when there are twenty orders a
  customer), selected so its facts show under the tree. **Explain analyse** (⇧⌥⌘E, or the button
  above the plan) runs the join and adds **Actual rows**, **Loops** and **Time**, the shares
  going by time, and a ⚠ on rows ten times off their estimate. **Text** shows the plan in
  PostgreSQL's layout; **Copy text** and **Copy JSON** copy either. The same works on MySQL 8.4
  (iterator plans, with `explain_json_format_version` switched to 2 around the explain and put
  back), MariaDB (`ANALYZE FORMAT=JSON`), MySQL 8.0 (estimates only) and SQL Server
  (`SHOWPLAN_XML`, and `STATISTICS XML` for the actual plan, which the driver reads in place of
  the statement's rows). On a careful data source Explain analyse asks first; on a read-only
  one an analysed `DELETE` is refused and a write hidden in a function fails in the read-only
  transaction. Departures from the design: none of substance; the costliest step's facts show
  under the tree rather than only on hover, and MariaDB's query blocks have a time but no row
  count, so plans carry actual rows as optional. Covered by parser tests on plans recorded from
  every server, engine tests explaining to both depths on PostgreSQL, MySQL, MariaDB and SQL
  Server, the read-only engine test, and kittest tests of the view and of the exit on the
  PostgreSQL test server. Still to try by eye: a plan of a few hundred steps, for scrolling and
  folding.

  **Exit:** on the PostgreSQL test server, ⌥⌘E on a join of `orders` and `customers` shows a
  tree whose costliest step is highlighted, and **Explain analyse** adds the actual rows.
- **W11 — Read-only on every engine (S–M):** built; designed on 2026-10-31 in
  [A well-rounded app](well-rounded.md#w11--read-only-on-every-engine), with each engine's
  guard. The read-only level (W2) and the MCP server use each engine's own read-only mode, so
  the database refuses a write wherever the engine has one, not only on PostgreSQL, MySQL,
  MariaDB and SQLite.
  - ClickHouse: a read-only connection sends `readonly = 2` with every request (2 rather than 1,
    so a `SELECT`'s own `SETTINGS` still run). An MCP login becomes optional there.
  - DuckDB: a file is opened with `access_mode = 'READ_ONLY'`. DuckDB's rule between programs,
    one writer or any number of readers, applies within DbRover too: a file is never open both
    ways in one process, which DuckDB would allow but where the reader would see stale and
    reused blocks. The MCP server, a process of its own, holds a file only during a call. An
    in-memory database can't be opened read-only and keeps the check alone.
  - SQL Server has no read-only transaction. Its data sources are served to MCP clients only
    through an MCP login, whose grants are what keeps them read-only, and the dialog says so.
    *Done in N0a* (2026-10-30).
  - Redis, Valkey, Dragonfly, MongoDB, Elasticsearch and OpenSearch have no read-only session
    (`READONLY`, read preferences and index blocks don't refuse one connection's writes), so
    their login stays the guard, as N1 to N3 built it.
  - **W11a — The plan:** the design and this entry.
  - **W11b — ClickHouse:** the setting on read-only connections, for read-only data sources and
    MCP.
  - **W11c — DuckDB:** read-only files, one configuration of a file at a time, and the MCP
    server holding a file only during a call.
  - **W11d — Manual:** each engine's guard, the ClickHouse login's `readonly = 2`, and this
    demo note.

  **W11 demo note:** built in #310, #311, #313 and #314. Make a ClickHouse data source on the
  test server read-only: its dialog no longer warns, and a console refuses an `INSERT` with
  DbRover's check, while `SELECT number FROM numbers(1) SETTINGS readonly = 0`, which the check
  reads as a `SELECT`, fails with ClickHouse's own "Cannot modify 'readonly' setting in
  readonly mode"; a query's own `SETTINGS max_threads = 1` still runs. Make a DuckDB file
  data source read-only: `SELECT nextval('orders_id')` fails with DuckDB's "attached in
  read-only mode", and a second data source on the same file can't connect for writing until
  the first disconnects, with an error that says so. An AI assistant's project now lists both
  without an MCP login, even one that allows changes, and `execute` is refused on them; a
  DuckDB file is free for the app to write between the assistant's calls. A DuckDB database in
  memory stays unserved, and its read-only level is the check alone, as the dialog says. SQL
  Server, Redis, MongoDB, Elasticsearch and OpenSearch are unchanged: their login is the
  guard. Departures from the design: none of substance; testing a read-only data source's
  connection now connects as its sessions will (read-only), and Project settings' note about
  data sources without logins names only those the server runs changes on. Covered by driver
  tests on ClickHouse and on DuckDB files, the engine's read-only tests on both, and two new
  MCP test binaries, `clickhouse` on the compose server and `duckdb` on files on every OS.
  Still to try by eye: a ClickHouse Cloud service, and an MCP login with `readonly = 2` there.

  **Exit:** a read-only ClickHouse and a read-only DuckDB data source refuse a write the
  statement check can't see, with the database's own error (on DuckDB a `SELECT` of a function
  that writes; ClickHouse's functions don't write, so a `SELECT` that lifts `readonly`, and an
  `INSERT` sent past the check); an MCP client can query a SQL Server data source that has an
  MCP login.
- **W12 — Charts from results (M):** built; designed on 2026-11-01 in
  [A well-rounded app](well-rounded.md#w12--charts-from-results). A bar, line or scatter chart
  of a result's columns, in a tab beside the grid, from the rows already fetched, exported as
  PNG or SVG like ER1's diagrams.
  - **Columns:** each column is a number, a time or text, from its declared type or, when the
    driver declares none, from its values. X starts as the first time or text column and Y as
    every other column of numbers; the kind starts as lines over time, scatter over numbers,
    bars otherwise. Any of them can be changed.
  - **Rows:** the grid's loaded rows, in its order and through its filter. A null or unreadable
    value is a gap, never a zero, and the line under the chart counts what was left out. Bars
    chart the first 250 rows, lines and scatter the first 50,000.
  - **Drawn with egui's shapes,** not `egui_plot`, from one pure layout into marks, in a new
    crate, `dbrover-chart`; the export draws the same marks, so the SVG is the chart on screen.
  - **Export** goes through ER1e's code (`Command::ExportPicture`, PNG through
    `dbrover-picture` with the bundled fonts, `crate::picture`'s formats and SVG helpers),
    shared rather than copied; the chart writes only its own marks as SVG.
  - **W12a — The plan:** the design and this entry.
  - **W12b — The chart:** `dbrover-chart`: column roles, the starting choice, series, ticks and
    the layout into marks, unit-tested.
  - **W12c — The chart tab:** **Grid** and **Chart**, the kind, X and Y, hover and the legend.
  - **W12d — Manual:** a section on charts, and this demo note.
  - **W12e — Export:** SVG and PNG through ER1e's export.

  **W12 demo note:** built in #319, #324, #325, #329 and the export layer, with a section on charts
  in [The Chart tab](../book/src/charts.md#the-chart-tab). Run
  `SELECT to_char(day, 'YYYY-MM') AS month, sum(total) AS total FROM orders GROUP BY 1 ORDER
  BY 1` on PostgreSQL and click **Chart** beside **Grid**: the months open as bars from zero,
  `X: month` and `Y: total` above them, "Charting 3 rows" under them, and hovering a bar
  shows its month and total. **Lines** joins them; **Grid** goes back to the rows, and nothing
  runs again. With `date_trunc('month', day)` in place of `to_char`, the next run keeps the
  chart open and starts as a line over time, its ticks dated. A null total is a gap, counted
  under the chart; a result with no numbers says so. **Export › SVG…** saves the chart as
  drawn, named `total by month.svg`, in light colours on white, and a browser shows it;
  **PNG at 1×, 2× or 3×** draws the same picture with the bundled fonts. Departures from the
  design: none of substance; the line under the chart reads "Charting 12 rows" rather than
  "12 rows", which the summary above the grid already says, and the menu is ER1's **Export ›**
  rather than a shared widget, which one menu didn't need. Covered by `dbrover-chart`'s unit
  tests, kittest tests of the tab, tests of the chart's SVG (drawn as a PNG too), and a
  whole-app test of the exit on the PostgreSQL test server: bars, an SVG and a PNG exported,
  then lines. Still to try by eye: a 50,000-point scatter's frame time, against the limit.

  **Exit:** a `GROUP BY` result of months and totals charts as bars and lines, and exports as an
  SVG a browser shows.
- **W13 — Schema compare (L):** built; designed on 2026-11-05 in
  [Comparing schemas](schema-compare.md), together with the Version control track's VC3. Two
  schemas, on one data source or two of the same engine, side by side with what differs
  (tables, columns, keys, indexes, views), and the script that turns one into the other, opened
  in a console to read and run by hand. It starts with PostgreSQL and reuses the object
  helpers' DDL (E-track). It was a non-goal in [Vision](vision.md) until 2026-10-29.
  - **Compared by name:** tables, columns (type, nullability, default, identity), primary,
    unique and foreign keys, checks, indexes and views; owners, grants, comments, storage and
    column order never. Renames aren't guessed.
  - **Read with the search path set to the schema,** so the same object in `staging` and
    `public` reads the same inside views, defaults and checks.
  - **The script** turns the left into the right in phases (views, indexes and foreign keys
    dropped first; tables dropped, created and changed through E4's `AlterTable`; foreign keys,
    views and indexes added last), in one transaction, and is never run by DbRover.
  - **W13a — The plan:** the design and this entry.
  - **W13b — The model and the comparison:** built; a new crate, `dbrover-schema`.
  - **W13c — Reading a PostgreSQL schema:** built; `Connection::describe_schema` and
    `Command::DescribeSchema`. Serial columns read as `serial`; an index's key keeps its
    ordering and operator class; partitions and extensions' objects are left out.
  - **W13d — The script:** built; the nine phases, with E4's `AlterTable` staged around
    foreign keys and `SET LOCAL search_path` to the left's schema, since the definitions it
    copies name the schema's own objects without it.
  - **W13e — The tab:** built; **Compare schema…** on a schema in the explorer, the sides,
    the differences, the definitions side by side with their differing lines marked, **Open
    script in console** and **Copy script**.
  - **W13f — Manual and demo notes,** with VC3's: built; a chapter,
    [Comparing schemas](../book/src/schema-compare.md), with `dbrover schema` in it.

  **W13 demo note:** built in #483, #485, #489, #492, #495 and #498, with VC3 in #493 and
  #497. On PostgreSQL, right-click `staging` → **Compare schema…**, pick the same data source
  and `public` on the right and **Compare**: the list shows `~ orders` ("1 column added") and
  `+ orders_customer_id_idx`; selecting `orders` shows both `CREATE TABLE`s side by side with
  the new column's line marked. **Open script in console** opens a script that sets the search
  path to `staging`, adds the column and creates the index in one transaction; run it, then
  **Compare again**: "The schemas are the same." Departures from the design: the script sets
  `SET LOCAL search_path` to the left's schema, since the definitions it copies name the
  schema's own objects without it; a primary key keeps the right's name through `RENAME
  CONSTRAINT`; a side's schema is typed rather than picked from a list; the definitions name
  objects without their schema, so only real differences are marked; and the tab's title reads
  `staging → public`. Covered by `dbrover-schema`'s unit and golden tests, driver tests reading
  two schemas built alike as the same, kittest tests of the tab, a whole-app test from the
  explorer to the script in a console, and the exit as an engine test on the PostgreSQL test
  server, with a schema written from nothing and emptied again by the script. Still to come, if
  asked: sequences, functions, triggers, types and partitions; other engines' reading
  (MySQL, SQL Server, DuckDB, whose `ALTER TABLE` E4 already writes); a picture of the tab in
  the manual.

  **Exit:** comparing two PostgreSQL schemas that differ by a column and an index lists both
  differences, and running the script on one makes the comparison come back empty.
- **W14 — Settings in one place (M):** built; designed on 2026-11-01 in
  [A well-rounded app](well-rounded.md#w14--settings-in-one-place). The keymap, the custom
  actions and each project's settings become pages of the Settings tab, in place of the keymap
  and actions windows and the Project settings modal, and its search finds them all.
  - **Sidebar:** the five categories, then **Keymap** and **Custom actions**, then a
    **Projects** caption with one entry per project. Right-click a project → **Project
    settings…** opens its page.
  - **Keymap and Custom actions** list what `keymap.toml` and `actions.toml` hold in cards,
    with each file's problems at the top and **Create** and **Reload** at the bottom; editing
    stays in the files.
  - **A project's page** has the MCP toggle and rows Project settings has today, saved with
    **Save project settings**; unsaved changes are kept across pages and marked in the sidebar.
  - **Search** finds shortcuts, custom actions and projects as well as settings.
  - **View → Keymap…** and **View → Custom actions…** (renamed from Actions…) stay and open
    their pages, keeping the ids `view.keymap` and `view.actions`.
  - **W14a — The plan:** the design and this entry.
  - **W14b — Pages, and the keymap's:** `Page`, search items, the Keymap page.
  - **W14c — Custom actions:** the page; the actions window goes.
  - **W14d — Projects:** the project pages; the modal goes.
  - **W14e — Manual:** settings, shortcuts, customising, MCP and explorer chapters, the
    pictures, and the demo note.

  **W14 demo note:** built in #346, #348, #350, #355 and the manual's layer, described in
  [Settings](../book/src/settings.md). Open **View → Settings…**: below Updates are **Keymap**
  and **Custom actions**, then **Projects** with each project. **Keymap** lists every action in
  cards (Console, Grid, Editor, File, App, then your custom actions), with its id and keys;
  write `"console.walk" = "f6"` in `keymap.toml` and click **Reload** at the top of the page,
  and the problem is listed there, while the status bar's **keymap.toml: 1 problem** opens the
  same page. **Custom actions** shows each action of `actions.toml` in a card, a command with
  its stdin, output, timeout and whether it is trusted. Type *format* in **Search settings**:
  the Format and Format all shortcuts show under **Keymap › Console** beside the Editor's
  formatting settings, and the sidebar counts them. Right-click a project → **Project
  settings…**: the tab opens on its page; switch on MCP and tick **Write**, go to another page
  and back, and the change is still there, with a dot by the project's name; **Save project
  settings** writes `projects.toml` and the dot goes. **View → Keymap…** and **View → Custom
  actions…** (renamed from Actions…) open their pages, and no keymap, actions or project
  settings window is left. Departures from the design: the Keymap and Custom actions pages have
  their file's path and links at the top rather than the bottom, since they are long; a
  search's heading counts matches ("3 matches"), as not everything found is a setting. Covered
  by kittest tests of each page, of the menus and status bar links that open them, of search
  across settings, shortcuts, actions and projects, and of a project's draft kept across pages,
  saved and discarded, with unit tests of the keymap's sections and search. Still to try by
  eye: a sidebar with many projects, on a small window.

  **Exit:** **View → Settings…** lists Keymap, Custom actions and each project in its sidebar;
  right-click a project → **Project settings…** opens its page, where allowing writes and
  saving writes `projects.toml`; searching *format* finds the Format shortcuts beside the
  Format SQL settings; no keymap, actions or project settings window is left.
- **W15 — Server activity (L):** built; designed on 2026-11-25 in
  [Server activity](server-activity.md), its questions answered the same day, as proposed. What
  is running on a database server and stopping it:
  the server's sessions and their statements, who is waiting on whose locks, and **Cancel
  query** and **Kill…**, in a tab per data source. It starts with PostgreSQL, then MySQL and
  MariaDB, SQL Server and ClickHouse; SQLite and DuckDB run inside DbRover, and the cloud
  warehouses and NoSQL engines are left for later, each one's needs recorded in the plan.
  - **The tab:** right-click a data source → **Server activity**; one row per session (id,
    user, database, application, state, for how long, statement), waiting sessions drawn under
    the session that blocks them with the lock they wait for, DbRover's own sessions named,
    idle and background sessions hidden unless they block, and the selected one's details.
  - **Refreshed every 5 s** while the tab is shown, one read at a time on a connection of its
    own; **Pause**, **Refresh**, and the interval in Settings. Reads aren't recorded.
  - **Cancel and Kill** under the safety level: refused on a read-only data source, asked
    first on a careful one naming it, Kill asked on a normal one too; the session matched by
    its start time so a reused id is never stopped; recorded in History as **Activity**.
  - **What a login may see** is told under the toolbar with the privilege that shows more
    (`pg_read_all_stats`, `PROCESS`, `VIEW SERVER STATE`).
  - **MCP:** `server_activity` with a new `activity` permission, off by default;
    `stop_session` with `activity` and `admin`.
  - **W15a — The plan:** the design and this entry.
  - **W15b — The model and PostgreSQL:** core types, the blocking tree, `Connection::
    server_activity`, `stop_session` and `own_session`, and a conformance check with one
    connection holding a row lock and another waiting on it.
  - **W15c — The engine and the history:** commands, the tab's session, the safety check,
    `HistorySource::Activity`.
  - **W15d — The tab:** the list, the tree, filters, details, the timer, Cancel and Kill.
  - **W15e — MySQL and MariaDB:** row locks, MySQL's metadata locks, a login without `PROCESS`.
  - **W15f — SQL Server:** sessions without requests, `KILL` behind a `login_time` check, no
    Cancel.
  - **W15g — ClickHouse:** `system.processes`, Cancel only.
  - **W15h — MCP:** the permission and the two tools.
  - **W15i — Manual and demo note:** a chapter with pictures, and the exit as an engine test.

  **W15 demo note:** built in #694, #695 and #697 to #703, described in
  [Server activity](../book/src/server-activity.md). On a PostgreSQL data source made
  **Careful**, run `UPDATE orders SET status = 'paid' WHERE id = 3` in a console (it starts in
  manual commit, so the row stays locked), and the same `UPDATE` from `psql`. Right-click the
  data source → **Server activity**: the `psql` session is **waiting**, indented under
  *DbRover: Orders.sql*, **idle in transaction**; click it and its details say it waits for
  *ShareLock on a row of orders, held by transaction 812*, **Held by** the console's pid.
  **Cancel query** on it runs at once and its statement fails in `psql`; **Kill…** on the
  console asks *Kill session 4211 on "production"?* with the `pg_terminate_backend` statement
  it will send; **Kill** ends it (the console finds its session gone at its next run, as W3 built), and
  History lists both under **Server activity**, *Ended session 4211 (…), idle in transaction
  for 2 min, last ran UPDATE orders …*. On a read-only data
  source both buttons are disabled with the reason. The tab reads every 5 s only while shown;
  **Pause**, **Refresh** and the interval are in its toolbar, and **Settings › Server
  activity** sets a new tab's. MySQL and MariaDB show their threads, `sys.innodb_lock_waits`'
  and `INNODB_LOCK_WAITS`' blockers, and `KILL QUERY` / `KILL CONNECTION` (`KILL QUERY ID` on
  MariaDB); SQL Server its sessions and `blocking_session_id`, with only Kill, sent behind a
  check of the session's `login_time`; ClickHouse its running queries from `system.processes`,
  with only Cancel. With a project's new **Server activity** permission, an assistant gets
  `server_activity`, and with **Admin** too `stop_session`. Departures from the design: the
  toolbar's interval is the tab's own and doesn't rewrite the setting; a stop the engine never
  offers is hidden rather than disabled; SQL Server refuses a login without `VIEW SERVER
  STATE` even its own statement, so none is shown; ClickHouse 25.8 refuses `system.processes`
  outright without `SELECT` on it, which the tab shows as the server's message; the MCP tools
  run outside the per-call transaction; DbRover can't tell it is behind PgBouncer (found
  against the `pgbouncer` service), which the manual says. Covered by
  `conformance::check_server_activity` on PostgreSQL, MySQL, MariaDB and SQL Server (a row
  held in an open transaction, a waiter, Cancel and Kill, a stale kill), each driver's test of
  a login without the privilege, ClickHouse's cancel of a running query, engine tests of
  naming DbRover's sessions, the refusals and the history (with `w15_exit`), kittest tests of
  the tab on a careful and a read-only data source, and `dbrover-mcp`'s `activity` test. Still
  to come, if asked: Trino, Redshift (with C7), a cluster's other ClickHouse nodes, MariaDB's
  metadata locks, killing several sessions at once, and a server dashboard of counters.

  **Exit:** on PostgreSQL, with one session holding a row lock in an open transaction and
  another waiting on it, Server activity shows the waiter under its blocker with the lock it
  waits for; **Cancel query** on the waiter stops its statement; **Kill…** on the blocker of a
  careful data source asks, naming the data source, then ends the session and releases the
  lock, and History lists the kill as **Activity**; on a read-only data source both are
  refused.
- **W16 — Searching a database's data (L):** built; planned on 2026-11-25 in
  [Searching a database's data](data-search.md), its questions answered on 2026-11-26 as
  proposed. Pick
  a data source, a schema or some tables, type a value, and DbRover finds the rows that hold
  it, grouped by table; each match opens in a console on its row. Second in the competitor-gap
  review of 2026-11-25, after server activity: DBeaver, DataGrip, TablePlus and DBX all have
  it. It starts with PostgreSQL, SQLite and DuckDB, then MySQL, MariaDB, SQL Server and
  ClickHouse, then Trino and the engines that bill each read, which ask first; Elasticsearch,
  OpenSearch and MongoDB are left for a following milestone, Redis, Cassandra and DynamoDB out.
  - **The search:** one statement per table, on the columns whose type can hold the value:
    text with `LIKE` (**Contains** or **Whole value**, ignoring case or not), numbers, UUIDs and
    dates as whole values in their own columns; `%` and `_` escaped with each dialect's escape
    character; only the key and searched columns read.
  - **Limits:** one table at a time on a connection of its own, smallest first, 15 s and 100
    rows per table, **Cancel**, and progress across tables; set in **Settings › Data search**.
  - **Safety and cost:** every statement in the engine's read-only mode, on every data source;
    a careful data source asks before more than one table; BigQuery, Athena, Snowflake and
    Databricks always ask, with BigQuery's dry-run estimate, and only on a schema or a table.
  - **History:** one entry per search, origin **Search**. **MCP:** `search_data` behind `read`,
    refused on the engines that bill each read.
  - **W16a — The plan:** the design and this entry.
  - **W16b — The search's shape:** the core model, the value's reading, and `search_statement`
    with its `LIKE` escaping for every SQL dialect, golden tested.
  - **W16c — PostgreSQL, SQLite and DuckDB:** `Connection::searchable_tables`, and the
    conformance check `check_data_search` on a seeded schema of hard values.
  - **W16d — The engine and the history:** commands, the search's session, read-only mode, the
    time limit, the cap, Cancel, the careful question, `HistorySource::Search`.
  - **W16e — The tab:** the menus, the scope picker, results by table, Open row, Open all, the
    settings.
  - **W16f — MySQL, MariaDB, SQL Server and ClickHouse:** their columns, through the same check.
  - **W16g — Trino and the engines that bill each read:** their columns, the question with an
    estimate, Redshift turned off until C7.
  - **W16h — MCP:** `search_data`.
  - **W16i — Manual and demo note:** a chapter with pictures, and the exit as an engine test.

  **W16 demo note:** built in #705 and the eight layers stacked on it, described in
  [Searching data](../book/src/data-search.md). Right-click the shop's data source → **Search
  data…**, type `an` and press Enter: the progress line counts the tables, *main.customers*
  shows *Frances Allen* with `an` highlighted, *main.orders* five cancelled orders, and
  *main.products* a product, each with **Open row** and **Open all**, and the table of numbers
  is folded into *1 table with no column that can hold the value*. **Open row** opens a console
  on `SELECT * FROM "main"."customers" WHERE "id" = '8'`, editable. On a careful data source
  the search first asks *Search 3 tables of "shop" for "an"?*. On PostgreSQL, a table another
  session holds locked is listed *timed out after 15 s* with **Retry**, and the search goes on;
  **Cancel** keeps what was found. History lists each search once under **Data searches**,
  with the matching tables' statements. Settings › Data search sets the time limit, the rows
  per table and whether views are searched. On BigQuery, Athena, Snowflake, Databricks and
  Trino, **Search data…** is on a schema or a table only, and asks: BigQuery with the bytes its
  dry runs add up to. An assistant gets `search_data` with **Read**. Departures from the
  design: whether an engine is searched is `Dialect::data_search`, not a `Capabilities` field,
  since the warehouses have no `Capabilities`; Trino asks first too, as a lake's tables are read
  whole, and Synapse and Fabric wait with Redshift; those five engines list a search's tables by
  walking the catalog the explorer shows, with no row estimate or key, and a table without a key
  reads every column a search could compare, so a row found can be opened by its values;
  ClickHouse lists its primary key columns as the key, though they don't make rows unique;
  SQL Server and PostgreSQL search only the database the data source connects to; the time
  limit is kept by cancelling the statement on every engine, and on PostgreSQL by the read-only
  transaction's `statement_timeout`, with the cancel two seconds behind it (cancelling at the
  same moment cancelled the `ROLLBACK` that followed, one run in three); SQLite's columns
  declared as decimals are compared as numbers, since it keeps `42.50` as `42.5`; the word
  indexes a later **Words** match would use aren't recorded yet; the highlighting is the same
  match done again on the text returned, so a collation's accent folding finds a row it doesn't
  highlight; Retry asks about the time limit, not again about cost; MCP's searches are recorded
  as the client's, as its other statements are. Covered by `dbrover_sql`'s golden tests on
  every dialect, `conformance::check_data_search` on PostgreSQL, SQLite, DuckDB, MySQL,
  MariaDB, SQL Server and ClickHouse (and Trino in the nightly workflow), engine tests of the
  plan, the cap, the careful question, a locked table timing out, Cancel and the history (with
  `w16_exit`), kittest tests of the tab, and `dbrover-mcp`'s `search` test. Not tried against
  BigQuery, Athena, Snowflake or Databricks themselves, which need accounts. Still to come, if
  asked: a **Words** match on the engines' word indexes; Elasticsearch, OpenSearch and MongoDB;
  Redshift; a row of a DuckDB attached database opens in the default database, since the
  console's row query names a schema only; searching several data sources at once.

  **Exit:** on the PostgreSQL test server, searching a schema for `o'brien` lists `customers`
  and `notes` with the matching rows and columns, and nothing else; `50%_off` finds only the
  literal text; `1042` finds the order by its id and the customer by their phone; a UUID finds
  its row by its key; double-clicking a match opens a console on that row; a table locked by
  another session times out and the search goes on; Cancel keeps what was found; a careful
  data source asks first; History lists the search once, as **Search**.
- **W17 — Dump and restore (L):** built; planned on 2026-11-27 in
  [Dump and restore](dump-restore.md), its questions answered the same day as proposed. A database, some schemas or some tables written to a
  file by the engine's own program, and read back, optionally on a schedule. Third in the
  competitor-gap review of 2026-11-25, after server activity and searching data: all seven tools
  compared have it, four of them free. It starts with PostgreSQL (`pg_dump`, `pg_restore`,
  `psql`), then MySQL and MariaDB (`mysqldump`, `mariadb-dump` and their clients), then SQLite's
  backup and DuckDB's `EXPORT DATABASE`, which need no program; SQL Server (`sqlpackage`),
  MongoDB and ClickHouse are left for later, the billed and cloud engines out.
  - **The programs:** found, not shipped: the path set in Settings, `PATH`, then the places
    installers put them; each copy's version read, and the one that fits the server's version
    chosen and shown; a `pg_dump` older than the server refused, with how to install one.
  - **Secrets:** the data source's password, token or password command's output in a file only
    the user can read (`PGPASSFILE`, `--defaults-file`), removed once the program has connected;
    never on the command line or in the environment. TLS and the SSH tunnel come from the data
    source, so **Copy command** gives a command that works in a terminal.
  - **Formats:** PostgreSQL custom by default, directory and plain SQL; MySQL and MariaDB plain
    SQL; `.sql.gz` written and read by DbRover; schema only, data only, chosen schemas and
    tables.
  - **Restore safety:** refused on a read-only data source; every restore asks, into a new
    database by default; into an existing database of a careful one, its name typed; owners and
    privileges left out by default.
  - **Progress:** in the status bar with **Cancel**, the program's lines in the log console, a
    `.partial` file renamed when the run ends well. **History:** one entry per run, origins
    **Dump** and **Restore**.
  - **Schedules:** saved dumps in `dumps.toml`, run by DbRover while it is open with one catch-up
    run at the next start, and by `dbrover dump run` from the operating system's scheduler.
    **MCP:** none.
  - **W17a — The plan:** the design and this entry.
  - **W17b — Finding the programs:** the core model, a `dbrover-dump` crate with the search
    places, version reading and choice, and every engine's arguments and secret files, golden
    tested.
  - **W17c — PostgreSQL dump:** the engine's run, its secret file, tunnel, progress, Cancel,
    `.partial` file and `HistorySource::Dump`, against the compose PostgreSQL.
  - **W17d — PostgreSQL restore:** reading a file, a new database, `pg_restore` and `psql`, all
    or nothing, chosen tables, `HistorySource::Restore`.
  - **W17e — The dialogs:** **Dump…** and **Restore…**, the confirmations, the status bar, and
    **Settings › Dumps › Programs**.
  - **W17f — MySQL and MariaDB:** their programs, the `DEFINER` filter, the same tests.
  - **W17g — SQLite and DuckDB:** the backup API and `EXPORT DATABASE`, on every runner.
  - **W17h — Saved and scheduled dumps:** `dumps.toml`, **Settings › Dumps**, the schedule's
    clock, keeping the last few, and `dbrover dump run`.
  - **W17i — Manual and demo note:** a chapter with pictures, and the exit as an engine test.

  **W17 demo note:** built in #719 and the eight layers stacked on it, described in
  [Dump and restore](../book/src/dump-restore.md). Connect a PostgreSQL data source, right-click it
  → **Dump…**: the dialog names the `pg_dump` it found and its version beside the server's
  (*pg_dump 18.6, /opt/homebrew/bin/pg_dump, for a server of version 17.11*), the custom format
  by default, the file `dbrover-2026-11-27-141203.dump` in `Documents/DbRover dumps/<data
  source>`; **Dump** runs it in the status bar with its tables and bytes and **Cancel**, and History
  lists it as **Dump** with the command, `--dbname=host=… sslmode=…` and no password, which is in a
  `PGPASSFILE` of the data folder's, removed after. **Restore…** of that file reads it first
  (*PostgreSQL custom dump, 2 tables, made by pg_dump 18.6 from PostgreSQL 17.11*), restores into
  `dbrover_restored` by default, owners and privileges left out, all or nothing, and asks *Restore
  shop.dump into a new database "dbrover_restored" on "warehouse"?*; into an existing database of
  a careful data source only once its name is typed; on a read-only one it is disabled with the
  reason. A `pg_dump` older than the server is refused with `brew install libpq` or `apt install
  postgresql-client-17`. MySQL and MariaDB dump and restore with their own clients, the `DEFINER`
  clauses taken out on the way in; SQLite copies itself with `VACUUM INTO` and DuckDB exports
  Parquet or CSV, each restored into a new file. **Save…** keeps a dump in `dumps.toml` with a
  daily, weekly or every-few-hours schedule; **Saved dumps…** turns it on here, runs it now, and
  shows its last run; a run missed while DbRover was closed runs once a minute after it opens, and
  `dbrover dump run nightly-shop` runs one from cron. Departures from the design: model types came
  with the layers that use them; the password file is removed when the program ends, not when it
  connects, since parallel jobs connect later; chosen tables restore through `pg_restore --table`,
  without their indexes, keys and triggers, which `pg_restore --list` can't tie to a table;
  `mysqldump` also gets `--no-tablespaces`, as MySQL 8 asks for the server-wide PROCESS privilege
  to dump them; a MySQL password is quoted with the quote it lacks, and one whose quotes and `#`
  the option file can't hold is refused; the dialogs dump what was right-clicked, without the
  plan's **Change…** picker; **Copy command** is disabled through an SSH tunnel and for SQLite and
  DuckDB, whose commands show in the log and History once run; Dump is offered on a connected data
  source only, so a password the session lacks is asked for but the dump isn't sent again by
  itself; an in-memory DuckDB and MotherDuck aren't dumped; a SQLite restore doesn't offer to add
  the new file as a data source; saved dumps are managed from the data source's **Saved dumps…**
  rather than a list in Settings, where **Settings › Dumps** sets the programs' paths, trusted when
  typed there and not when they arrive in a synced `settings.toml`; dump files are named to the
  second, with no `file` pattern; the engine reads saved dumps on request; a restore's default
  database drops the dump's date (`warehouse_restored`). Covered by `dbrover-dump`'s golden tests
  (search places per system, version strings, choice, connection strings, TLS spellings,
  password and option files, arguments, file kinds, archive listings, the owner and `DEFINER`
  filters), engine tests on the compose PostgreSQL (every format dumped and restored, chosen
  tables, all or nothing, Cancel, an SSH tunnel, an awkward password, `w17_exit`), MySQL 8.4 and
  MariaDB 11.4 (both families, `DEFINER` kept and left out), SQLite and DuckDB on every runner,
  saved dumps and `dbrover dump run`, and kittest tests of the dialogs, the careful question, the
  read-only refusal, a too-old `pg_dump`, a SQLite round trip and a saved dump run now. CI runs the
  clients from the servers' own images through `docker/clients`, installing nothing. Not tried by
  hand on Windows, where CI has no servers. Still to come, if asked: SQL Server (`sqlpackage`),
  MongoDB (`mongodump`), ClickHouse, a scope picker, restoring chosen tables with their
  constraints, and MCP.

  **Exit:** on the PostgreSQL test server, **Dump…** on a database writes a custom dump through
  the program DbRover found and named, with no password on its command line or in its
  environment; **Restore…** of that file into a new database asks first and gives the same
  tables and rows; a plain dump with an error in it, restored all or nothing, leaves the new
  database empty; a cancelled dump leaves no file; a read-only data source refuses a restore,
  and a careful one asks for the database's name; a `pg_dump` older than the server is refused
  with how to install one; History lists the dump and the restore once each; a saved dump due
  while DbRover was closed runs once at the next start.

- **W18 — Users beyond PostgreSQL (L):** built; planned on 2026-11-27 in
  [Users beyond PostgreSQL](users-beyond-postgres.md), its questions answered the same day as
  proposed. MySQL's and MariaDB's `'name'@'host'` accounts and roles, and SQL Server's logins,
  server roles, database users and database roles, listed in the explorer and created, changed,
  renamed and dropped through E3's dialogs and review panel. Third in the competitor-gap review
  of 2026-11-25: DataGrip, TablePlus and DBX all have it.
  - **The explorer:** **users** and **roles** folders at the top of a MySQL or MariaDB data
    source; **logins** and **server roles** at the top of a SQL Server one, and **users** and
    **roles** in each database.
  - **The dialogs:** New, Edit, Rename and Drop for each kind; an account's password, plugin,
    lock, expiry, limits, roles and default roles, and its global and database privileges; a
    login's kind, password policy, server roles and user mapping; a user's login, default
    schema and database roles. Finer grants are listed with **Revoke**.
  - **Passwords:** hashed on the client in each plugin's form (MySQL's
    `caching_sha2_password` and `mysql_native_password`, MariaDB's, SQL Server's `HASHED`),
    except where the server would check the password, and never kept.
  - **Safety:** always previewed; careful data sources ask, read-only ones refuse; granting
    administration is flagged; Drop says what it breaks (definers, orphaned users, owned
    schemas); a login without the privileges sees what it may, and why not more.
  - **History:** as E3, **Object helper**, redacted. **MCP:** nothing new proposed.
  - **W18a — The plan:** the design and this entry.
  - **W18b — The model and the statements:** core types, `UserModel::Accounts` and
    `LoginsAndUsers`, the builders for MySQL, MariaDB and SQL Server, the three password
    hashes, and the redaction of SQL Server's `HASHED` literal, golden tested.
  - **W18c — MySQL and MariaDB, read and round trip:** the folders, `describe_principal`,
    `user_management`, privileges at every level, definers; `check_accounts` on both servers.
  - **W18d — SQL Server, read and round trip:** logins, server roles, each database's users
    and roles, permissions, orphaned users; `check_logins`.
  - **W18e — The MySQL and MariaDB dialogs:** the menus, New user and role, Edit, Lock,
    Expire, Rename, Drop, Copy DDL.
  - **W18f — The SQL Server dialogs:** logins of each kind, server roles, database users and
    roles, Map to login, Drop with users and schemas, Copy DDL.
  - **W18g — Manual and demo note:** the Users and roles chapter extended, with pictures, and
    the exit as an engine test.

  **W18 demo note:** built in #720 and the six layers stacked on it, described in
  [Users and roles](../book/src/users-roles.md). On a MySQL data source signed in as `root`,
  expand **users**: `dbrover@%`, `root@%` and `root@localhost`, and **roles** beside it.
  Right-click **users** → **New › User…**, type `report` and a password twice: the SQL reads
  `` CREATE USER `report`@`%` IDENTIFIED WITH caching_sha2_password AS '<redacted>' ``, and
  under the password *Hashed on this computer for caching_sha2_password*. Open **Privileges**,
  add the `dbrover` database and tick `SELECT`; tick `SUPER` on `*.*` and a warning names it
  above **Execute**, which turns red. Execute, log in as `report` from a new data source, and
  its tables are there; **Lock or unlock…** on it writes `ACCOUNT LOCK`, and the next login is
  refused. On MariaDB the same, with `IDENTIFIED BY PASSWORD '*…'`, one default role, and roles
  without a host. On SQL Server as `sa`, **logins**, **server roles**, and each database's
  **users** and **roles** are listed; **New › Login…** with **Enforce password policy** unticked
  writes `PASSWORD = 0x<redacted> HASHED`, ticked writes the password as typed, and **Map to
  databases** adds `EXEC [dbrover].sys.sp_executesql N'CREATE USER …'` and its roles. Drop on a
  login drops its users first unless unticked; Drop on a user gives its schemas to `dbo`. History
  keeps every statement with the password or hash redacted, and Copy DDL on a MySQL account
  copies `CREATE USER` and its grants without the password. Departures from the design:
  `check_accounts` and `check_logins` are each driver's round-trip tests, not conformance
  checks, since the statements are `dbrover-sql`'s, which `dbrover-core` can't use; MariaDB's
  `information_schema.USER_PRIVILEGES` leaves roles out, so global privileges are read from
  `SHOW GRANTS`, and its `JSON_VALUE` reads `true` as `1`; MariaDB refuses `RENAME USER` for a
  role, so the builder refuses it; MariaDB grants a new role to its creator, which the dialog
  says; SQL Server revokes server permissions only in `master`, so they are revoked through
  `[master].sys.sp_executesql`; `DROP ROLE` refuses a role with members, so Drop takes them out
  first; SQL Server won't drop a login that is connected, which the manual says; a login
  without `VIEW SERVER STATE` can't learn whether its session is encrypted (and
  `CONNECTIONPROPERTY` has no `encrypt_option`), so the data source's TLS or SSH setting answers
  then; the menus aren't disabled for a login without the privilege, since they are drawn
  before the server is asked: the dialog says what is missing and has nothing to execute; no
  Copy DDL for SQL Server's principals, since a SQL login can't be written without a password;
  MariaDB's statement time limit isn't offered; the review panel's note about the password no
  longer says SCRAM on these engines; the history's redaction gained SQL Server's `0x…` hash and
  a contained user's `N''…''` password inside `sp_executesql`, which it showed before. Covered
  by golden tests of every statement and of the three hashes (against hashes MySQL 8.4 and
  MariaDB 11.4 made and one SQL Server 2022 accepted), each driver's round trip against the
  compose servers (an account or login made with a client-hashed password logs in and reads,
  is locked or disabled and refused, renamed and dropped; what a login without the privileges
  sees), engine tests of the history's redaction and Copy DDL (with `w18_exit`), and unit tests
  of the dialogs. Not tried live: `mysql_native_password` on MySQL (off on 8.4), MariaDB's
  `ed25519`, Windows and Microsoft Entra logins, contained users, and the managed services
  (RDS, Cloud SQL, Azure). Still to come, if asked: a grants editor on tables and schemas for
  every engine, PostgreSQL first; Copy DDL on SQL Server; ClickHouse's, Snowflake's and the NoSQL
  engines' users; Redshift with C7.

  **Exit:** on MySQL and MariaDB, a user created with a password, `SELECT` on a database and a
  default role logs in from a new data source and reads; locked, its login is refused;
  dropped, it is gone. On SQL Server, a SQL login with a user that is a member of
  `db_datareader` logs in and reads; disabled, it is refused; dropped with its users, nothing
  is left. Careful data sources ask first and read-only ones refuse; no password or hash
  appears in the history, the log or the review panel.

- **W19 — Images, bytes and shapes in the value panel (M):** built; planned on 2026-11-29 in
  [Images, bytes and shapes in the value panel](value-viewers.md), its twelve questions
  answered on 2026-11-30, all as proposed. The value panel beside the grid shows an image as a picture, any other bytes in a
  hex view, and a geometry as a shape on plain axes, each copied and saved as its raw bytes.
  Fourth in the competitor-gap review of 2026-11-25: DataGrip, DBeaver and DBX all have it.
  - **Choosing the viewer:** from the column's declared type, then the value's first bytes or
    its text (PNG, JPEG, GIF, WebP, BMP, ICO and SVG drawn; PDF, archives and other formats
    named); **Show as** to override, kept down a column.
  - **Size:** up to 64 KiB of each value kept in the grid as the engine's hex, in one shared
    module instead of each driver's 64-byte rule; a longer value fetched by the row's key when
    the panel shows it, up to 64 MiB, with Cancel; a keyless result says why it can't.
  - **The hex view:** offset, 16 bytes in two groups, the bytes as text; only the rows on
    screen drawn; Copy as hex, the engine's literal, Base64 or text; **Save…**; **Load from
    file…** on a grid that can be edited.
  - **Geometry:** PostGIS (`geometry`, `geography`, as hex EWKB), MySQL's and MariaDB's stored
    form, GeoPackage and SpatiaLite blobs, DuckDB's `GEOMETRY`, SQL Server's `geometry` and
    `geography`, ClickHouse's geo types, and WKT and GeoJSON in any text; drawn with egui's
    painter, with WKT, EWKT and GeoJSON beside it; **Map of column** for the loaded rows.
  - **Network:** none by default. A basemap (OpenStreetMap or a tile URL of one's own) is
    opt-in in Settings, for WGS 84 and Web Mercator shapes only.
  - **History and MCP:** nothing new.
  - **W19a — The plan:** the design and this entry.
  - **W19b — Bytes in the grid:** the shared spellings and inline limit, content signatures,
    `Dialect::value_content`, the drivers moved onto them, the cell's type in the panel, and
    **Settings › Grid**.
  - **W19c — The hex view and whole values:** the row's key in the panel, reading a value
    again by its key with Cancel, the hex view, Copy, Save.
  - **W19d — The image view, and loading a file:** the decoders and their limits, fit and
    zoom, Base64 and `data:` images; Load from file.
  - **W19e — Reading geometries:** a `dbrover-geometry` crate with each engine's readers, tested
    on values the servers made, and the panel's Geometry viewer (EWKT and GeoJSON).
  - **W19f — The map on plain axes:** drawing, zoom, pan, hover, **Map of column**, **Show on
    map** in the JSON tree.
  - **W19g — The basemap, opt-in:** the setting, Web Mercator, tiles with a cache and
    attribution, offline fallback.
  - **W19h — Manual and demo note:** the value panel's sections with pictures, the exit as
    `w19_exit`, and gap 4 of the comparison marked built.

  **Exit:** on the SQLite shop fixture, a product's photo shows as a picture with its format and
  size, **Save…** writes the same bytes, and **Show as › Hex** shows them with offsets; a 5 MB blob
  in a keyed table is fetched when shown and not before, and one in a join says why it can't
  be; on the MySQL test server a `POLYGON` in SRID 4326 is drawn on axes in longitude and
  latitude, and **Map of column** selects a row when its shape is clicked; PostgreSQL's `bytea`
  and a recorded PostGIS value show the same way; with the basemap off, no request leaves the
  app.

  **W19 demo note:** built in #755 and the seven layers stacked on it, described in
  [Query consoles › Results](../book/src/consoles.md#results). On the SQLite shop, run
  `CREATE TABLE photos (id INTEGER PRIMARY KEY, photo BLOB); INSERT INTO photos VALUES (1, x'00')`,
  open the table's data from the explorer, select the `photo` cell, open **Value** and choose
  **Load from file…** with any PNG or JPEG; **Submit**, and the cell reads `x'89504e47…'` (or, past
  64 KiB, `<PNG image, 2.3 MB>`), the panel draws the picture with its size in pixels, **Show
  as › Hex** shows its bytes with offsets, and **Save…** writes them back unchanged. Run
  `SELECT 'SRID=4326;POLYGON((2.33 48.85, 2.36 48.85, 2.36 48.87, 2.33 48.85))'` and the panel
  draws a triangle on axes labelled longitude and latitude; **Geometry** shows its EWKT and
  GeoJSON. **Settings › Value panel › Map background › OpenStreetMap** puts it on the map of
  Paris. Departures from the plan: the row's key reached the panel in W19c, with its first
  use; a long value is read on the explorer's connection, not the console's, so a console's
  unread rows and open transaction stay; **Load from file…** came with the image view in W19d;
  ⌘C stays the grid's; **Copy ▾** is **Copy as**, the bundled font having no ▾; the map's
  simplification runs each frame on the UI thread, its triangles worked out once; DuckDB 1.5's
  `GEOMETRY` arrives as a blob of WKB, and its `substring` takes no blob, so its part is cut
  from the value's hex; tiberius 0.13 keeps a column's UDT name to itself, so a SQL Server
  console reads a `geography` as a `geometry`, which a table's data tab doesn't; the screenshot
  scenes use `product_photos` and `stores` tables of their own rather than new columns of the
  shop's. Covered by golden tests of each dialect's read-by-key statement and binary literal,
  every geometry reader against values PostGIS 3.5, MySQL 8.4, MariaDB 11.4, SQL Server 2022
  and ClickHouse 25.8 wrote, engine tests of the read by key on SQLite, PostgreSQL, MySQL,
  MariaDB and SQL Server and of each server's geometries through a console (PostGIS behind
  `DBROVER_TEST_POSTGIS_URL`), the tile cache, and kittest tests of every viewer and of
  `w19_exit`. Not tried live: Snowflake's, BigQuery's, Trino's and Databricks's binary and
  geography values, which are golden tested from their documentation only; OpenStreetMap's real
  tiles, pictured and tested through a stand-in tile server.

- **W20 — DDL generation with options (L):** built; planned on 2026-11-30 in
  [Generating DDL with options](ddl-generation.md), its sixteen questions answered the same day
  as proposed.
  **Generate DDL…** for a table, some tables or a schema, with a preview, Copy, Open in console
  and Save, that can leave out the columns the engine marks as hidden, maintained by the system
  or computed, and the user's own internal columns by name pattern.
  - **The rules:** name patterns (`_*`, `__etl_*`, `orders.tenant_id`), a keep list and the
    engine's kinds, saved with the data source in `data_sources.toml`, and followed by
    **Copy DDL** too. No rule is on until the user sets one.
  - **What follows a column out:** constraints, indexes and computed columns that name it go
    too, listed; a key is never shrunk; a column the table can't exist without is kept, with the
    reason; views that read it are flagged.
  - **Parts and style:** constraints, indexes, comments, partitioning, storage options, the
    sequences the columns use, `DROP` first; schema-qualified names, `IF NOT EXISTS`.
  - **How:** written from the catalog through the object helpers' builder on PostgreSQL and SQL
    Server, as Copy DDL is today; on MySQL, MariaDB, SQLite, DuckDB and ClickHouse, the server's
    own statement split with the dialect's lexer and edited, so nothing the server stores is
    lost.
  - **Elsewhere:** schema compare can ignore the ruled-out columns; dumps are unchanged; MCP
    gains a read-only `generate_ddl`.
  - **W20a — The plan:** the design and this entry.
  - **W20b — The model, the rules and the splitter:** the column kinds, `ColumnRules`,
    `GenerateOptions`, `generate` with what it left out, and the stored-statement splitter,
    golden tested per dialect; Copy DDL's rebuild moved into `dbrover-sql`, unchanged.
  - **W20c — PostgreSQL:** generated and inherited columns, comments, partitioning, storage
    options, indexes, owned sequences, views that read a column; generated columns written as
    generated; round trip into a new schema.
  - **W20d — The tab, the rules and Copy DDL:** **Generate DDL…**, the rules dialog,
    `[data_source.ddl]`, Copy DDL following the rules, and SQLite.
  - **W20e — MySQL and MariaDB:** invisible columns, the generated invisible primary key,
    system versioning, `SHOW CREATE TABLE` edited; round trips on both servers.
  - **W20f — SQL Server:** hidden period, ledger, graph and computed columns, written as what
    they are; comments and indexes; round trip.
  - **W20g — DuckDB and ClickHouse:** their kinds and stored statements; ClickHouse's key
    columns kept.
  - **W20h — Schema compare and MCP:** the compare's filter and `generate_ddl`.
  - **W20i — Manual and demo note:** the chapter sections, pictures, and the exit as an engine
    test.

  **W20 demo note:** built in #764 and the eight layers stacked on it, described in
  [Creating and changing tables](../book/src/objects.md#generate-ddl). On the shop, right-click
  `customers` → **Generate DDL…**: a tab with its columns ticked, the parts and style, and
  `CREATE TABLE main.customers (…)`. Untick `email` and the preview loses it at once; **Remember
  these columns** saves `customers.email` as a rule, and **Copy DDL** on `customers` then
  copies it without `email`, the status bar saying *without 1 column (shop's rules)*.
  **DDL rules…** on the data source adds a loader's columns (`_fivetran_*`) and the kinds. On
  PostgreSQL, a schema with `tenant_id` in composite keys and `_loaded_at` everywhere generates
  without them, lists the primary keys in the warning colour and the foreign key that went,
  flags the view that reads `tenant_id`, writes a generated column as `GENERATED ALWAYS AS (…)
  STORED`, and runs into a new schema. On MySQL an `INVISIBLE` column and the generated
  invisible primary key go and the rest of `SHOW CREATE TABLE` stays as the server wrote it; on
  MariaDB a system-versioned table loses its period and keeps `PRIMARY KEY (id)`; on SQL Server
  Copy DDL writes computed and period columns as what they are and recreates the table, and
  without its hidden columns it is a plain table; on ClickHouse the sorting key's columns stay,
  with the reason. Schema compare ignores ruled-out columns, in the tab and with
  `--ignore-ruled-columns`, and MCP has `generate_ddl`. Departures from the design: Copy DDL's
  rebuild moved in W20c; the engine reads a scope once (`LoadDdlScope`) and the tab writes it;
  `LoadDdl` carries the rules from the app; the rules have a dialog of their own, from the data
  source's menu; DuckDB's generated columns, which its catalog doesn't mark, are read from the
  statement; MariaDB's self-extended primary key keeps its own columns; schema compare applies
  name patterns only; MySQL's round trips stay in the test login's database. Covered by golden
  tests per dialect, each driver's round trip against the compose servers, the app's tab and
  compare tests, the MCP test, and the exit as an engine test, `w20_exit`. Still to come, if
  asked: Snowflake's, Databricks' and BigQuery's DDL; owners, privileges and triggers as parts;
  DDL for another engine.

  **Exit:** on PostgreSQL, a schema with a `_loaded_at` column on every table and `tenant_id`
  in a composite key generates without them under the rules `_*` and `tenant_id`, lists the
  keys it left out, runs into a new schema, and compares equal to the source apart from what
  was listed; Copy DDL follows the same rules. On MySQL a table copies without its invisible
  columns and otherwise as `SHOW CREATE TABLE` gives it; on SQL Server a system-versioned table
  generates without its hidden period columns as a plain table. With no rules, Copy DDL copies
  what it did before.

- **W21 — Editor ergonomics (L):** built; planned on 2026-12-03 in
  [Editor ergonomics](editor-ergonomics.md), its eighteen questions answered the same day as
  proposed. Gap 5
  of [the comparison](comparison.md#gaps-worth-closing-soon) (quick open, split editors, a vim
  mode) with the three issues that belong with it: #227, #229 and #231.
  - **Toggle comment:** ⌘/ comments the lines the selection touches with the console's
    language's marker (`-- `, `#`, `//`) and uncomments them, in one undo step, in consoles and
    report files.
  - **Keys in the grid:** arrows, ⇧ and ⌘ with arrows, Page Up and Down move and extend the
    selection; the grid has keyboard focus of its own, so keys act on one grid.
  - **Quick open:** ⌘P finds open tabs, files, data sources, and tables, views and routines by a
    part of their name, from what the explorer has loaded and the server search it already
    uses; `>` (⇧⌘P) finds commands. It never connects.
  - **Split panes:** **Split right** (⌘\\) opens a new console on the same data source beside the
    focused one; **Move tab to next pane**; ⌘1 to ⌘4 focus a pane.
  - **Vim mode:** off by default; normal, insert, visual and replace modes, motions, operators,
    text objects (`is` being the statement), counts, registers with the system clipboard as
    `+`, `.`, undo per change, search and `:w :q :s`, in consoles and report files. The keymap's
    keys stay DbRover's in every mode. No visual block, marks, macros or mappings.
  - **The manual:** the Keyboard shortcuts page lists every key, the fixed ones and the dialogs
    Esc closes included.
  - **W21a — The plan:** the design and this entry; the comparison's gap 5 points here.
  - **W21b — Toggle comment:** `console.toggle-comment`, each language's marker, report files.
    Closes #227.
  - **W21c — Keys in the grid:** moving and extending the selection, the grid's focus. Closes
    #229.
  - **W21d — Every key in the manual:** Fixed keys completed, Dialogs made accurate. Closes #231.
  - **W21e — Split panes:** split, move and focus commands and keys; new consoles in the focused
    pane; **Open to the side** for files.
  - **W21f — Quick open:** the box, ranking shared with completion, tabs, files, data sources and
    commands.
  - **W21g — Quick open's catalog objects:** tables, views and routines from the explorer's
    catalogs and the server search.
  - **W21h — The vim machine:** modes, motions, operators, text objects, counts, registers, `.`
    and undo, with no UI, each case checked against Vim.
  - **W21i — Vim in the editor:** the events, the block cursor, the mode in the toolbar, the
    clipboard, `[editor]` in `settings.toml`, relative line numbers.
  - **W21j — Vim's search and command line:** `/ ? n N * #`, `:w :q :wq :{n} :s :noh`, `Ctrl-W`
    between panes.
  - **W21k — Manual and demo note:** the Vim mode section and its coverage, Quick open and panes
    in the manual, pictures, the comparison's rows marked built, and the exit as `w21_exit`.

  **W21 demo note:** built in #780 and the nine layers stacked on it, described in
  [Query consoles](../book/src/consoles.md#vim-mode), the
  [explorer](../book/src/explorer.md#quick-open) and [Keyboard shortcuts](../book/src/shortcuts.md). On
  the shop, select two lines and press ⌘/: both get `-- `, and ⌘/ or ⌘Z gives them back. Run
  `SELECT * FROM orders`, click a cell and walk the grid with the arrows, ⇧ to extend and ⌘C
  to copy. ⌘P and `ordit` ↵ selects `order_items` in the explorer, ⇧↵ opens its definition,
  and `>format` formats the statement. ⌘\\ opens a second console beside the first; ⌘1 and ⌘2
  move between them. Tick **Code → Vim mode**: the toolbar shows NORMAL, `dap` deletes a
  statement and `u` brings it back, `ciwfoo` Esc `w.` changes two words, `/order` ↵ `n` finds
  the second match and highlights them all until `:noh`, `:%s/order/order_count/g` changes
  every line in one undo step, `:w` saves the console and `Ctrl-W l` moves to the right-hand
  pane. Departures from the design, listed under
  [As built](editor-ergonomics.md#as-built): panes numbered in the dock's tree order; Quick
  open's commands are the menus'; the Vim machine does all the typing, its patterns are Rust's
  regular expressions, and its command line opens above the editor, where the find bar does;
  ⌘Z leaves insert mode; on Linux and Windows Ctrl-C, X and V stay copy, cut and paste.
  Covered by the Vim machine's case tables, each also run through Vim itself when
  `DBROVER_TEST_VIM` is set (CI's Linux job sets it), the editor's and the app's kittest tests
  for each layer, and the exit as a kittest test through the whole app, `w21_exit`. Still to
  come, if asked: visual block, marks, macros and mappings; `:e`, `:sp` and `:vs`; Vim's own
  pattern syntax.

  **Exit:** on the SQLite shop, ⌘/ comments two selected lines and ⌘/ gives them back, one undo
  step each; a click on a cell and ↓ ↓ ⇧→ selects two cells of the third row; ⌘P `ordit` ↵
  selects `order_items` in the explorer and `>format` formats; ⌘\\ opens a second console to the
  right, ⌘1 and ⌘2 move between them, and ↓ moves only the grid clicked last. With vim mode on,
  `dap` deletes a statement, `u` brings it back, `.` repeats `ciwfoo<Esc>`, `/order` `n` finds
  the second match, `:w` saves a file and ⌘↵ still runs. With it off, the editor's keys and undo
  are as before W21.

## Diagrams track

Pictures of a schema. Every other tool in [the comparison](comparison.md) has ER diagrams, and
they show what a database holds better than any list. ER1 was built on 2026-11-01; ER diagrams
were a non-goal in [Vision](vision.md) until 2026-10-29.

- **ER1 — Read-only ER diagrams (M):** designed on 2026-11-01 in
  [ER diagrams](diagrams.md), and built. A diagram of the tables you pick, or of a whole schema, with their
  columns and the foreign keys between them. It shows the schema and changes nothing in it:
  editing from the diagram is out of scope.
  - **Opening one:** right-click a schema → **Diagram…** picks its tables, all of them by
    default, with **Add the tables these reference** to grow the choice by one step of foreign
    keys. On a table, **Diagram with related tables** starts from it and the tables its keys
    join. The explorer selects one node at a time, so choosing tables happens in this dialog,
    not by multi-selecting in the tree. ClickHouse has no foreign keys, so the menus aren't
    offered there, nor on the engines without SQL.
  - **What loads:** each table's description, through the drivers' `describe_table`, which
    already returns columns, the primary key and foreign keys both ways (W5's
    `foreign_keys` and `referenced_by`). `Command::DescribeTables` describes a list of tables
    on the explorer's connection; the tab asks for eight at a time, so a schema of a hundred
    tables neither opens a hundred connections nor holds the explorer up.
  - **Layout:** automatic and layered (Sugiyama's method), in a new crate, `dbrover-diagram`:
    referenced tables in the first column, the tables pointing at them in the next, cycles
    broken at a self-reference or the last key found, crossings reduced by sweeping the layers
    in barycentre order, and tables no key joins in columns of their own. It is a pure
    function from boxes and keys to positions, tested without a window.
  - **The view:** a dock tab with egui 0.36's `Scene` for pan and zoom. Tables are boxes with
    their columns, the primary key and foreign-key columns marked, coloured like the
    explorer's icons; each key is a line from its columns to the table it references. Drag a
    table to move it; **Arrange** lays everything out again, **Fit** shows it all.
  - **Saved per project:** the data source, the tables in a diagram and where each one sits go
    in `diagrams/<project>/<name>.toml` in the settings folder, or `diagrams/_none/` for a data
    source in no project, so a diagram reopens as it was left and can be kept in Git. Columns
    and keys are described again on opening. A table dropped from the database is shown as
    missing rather than removed from the file. The data source's menu lists its diagrams.
  - **Export:** SVG, written from the same boxes and lines, and PNG at 1×, 2× or 3×, drawn from
    that SVG with `resvg`, which `egui_extras` already brings into the build. That copy draws
    no text, so its `text` feature is turned on, with the app's bundled fonts.
  - **Decided:** a data source outside any project keeps its diagrams in `diagrams/_none/`,
    since most are in none; the dialog asks to narrow a choice of more than 150 tables, to be
    confirmed by measuring it (layout about 1 ms, a frame about 1.2 ms, loading 0.28 s locally
    and about 12 s at 20 ms a round trip). Reasons are in [the design](diagrams.md#decisions).
  - **ER1a — The plan:** the design and this entry.
  - **ER1b — Describing many tables, and the layout:** `Command::DescribeTables`, and the
    `dbrover-diagram` crate's layered layout.
  - **ER1c — The diagram tab:** the menus, the dialog, loading a few at a time, and the
    `Scene` view with dragging, **Arrange** and **Fit**.
  - **ER1d — Saving and reopening:** the `diagrams/` folder, the **Diagrams** menu, tabs
    restored at start-up, missing tables, adding and removing tables.
  - **ER1e — Export:** SVG, and PNG through resvg.
  - **ER1f — Manual:** a chapter on diagrams and this demo note. The site's clip comes later.

  **ER1 demo note:** built in #315, #317, #320, #321, #327 and #328. On the shop, right-click
  `main` (or `public` on PostgreSQL) → **Diagram…**, keep every table and **Open**: customers
  and products sit in the first column, orders next, order items after, and a table no key
  joins in a column of its own; each key is a curve from its column to the one it refers to.
  Drag a table, close the tab and quit; start again and the data source's **Diagrams** menu
  reopens it as it was left, from `diagrams/_none/main.toml`. Drop a table from the database
  and it comes back dashed and **missing**. **Export › SVG…** writes a picture a browser shows,
  and **PNG at 2×…** the same drawn with DbRover's own fonts. Right-click a table in the tree
  for **Diagram with related tables**, and one in the diagram for **Add related tables** and
  **Remove from diagram**. Departures from the design: places are saved in whole points, so
  the file reads better and its events compare; the file names the schema the diagram was
  opened on; boxes are dragged anywhere on them, not by the header; and a line that would pass
  behind a box between its tables bends around it, added when the first export showed one
  looking as if it ended at the wrong table. Covered by the layout's unit tests, engine tests
  on SQLite and PostgreSQL (150 tables in batches), whole-app tests on SQLite (the dialog,
  related tables, moving, saving, reopening, a missing table, export) and the exit on the
  PostgreSQL test server. Still to do: the site's clip, and routing lines along the layout's
  dummy vertices so they cross each other less.

  **Exit:** on the PostgreSQL test server, right-click `public` → **Diagram…**, pick `orders`
  and tick **Add the tables these reference**: `orders`, `customers` and `products` appear,
  laid out with their keys drawn. Move `products`, quit, start again and reopen the diagram:
  `products` is where it was left. **Export › SVG…** writes a file a browser shows with the
  same boxes and lines.

## Reports track

Reports that combine several data sources into files with a declared schema, run again with new
parameters, with metrics per run and guardrails so a report can't take over the machine.
Planned on 2026-11-01 in [Reports](reporting.md), after W8, whose output layer it builds on.
RP1 started on 2026-11-02. Dashboards, schedules and sharing stay out (see
[Vision](vision.md)).

- **RP0 — The plan:** [Reports](reporting.md), this entry and the line in Vision.
- **RP1 — One source, one file** (built, in seven layers, 2026-11-02, after C0): a report
  file in `reports/` with parameters, run in a separate `dbrover report-worker` process with its
  guardrails, written to CSV and Excel through output schemas on W8's presets. Planned in
  [Reports](reporting.md#rp1--one-source-one-file). In layers, one PR each:
  - **RP1a — Plan:** RP1's layers, decisions and risks, and this entry. One `reports/` folder
    for every project, not one per project.
  - **RP1b — Output schemas:** columns with a name, a source column, a type, Excel's number
    format and a rule for values that don't fit, with exact decimal rounding.
  - **RP1c — The report file:** the `dbrover-report` crate: reading a report with its
    problems, typed parameters, file names, and the plan.
  - **RP1d — Running a report:** one source's rows, under its caps, into every output and a
    preview, read through DbRover's own drivers in read-only mode.
  - **RP1e — The worker:** `dbrover report-worker`, its JSON Lines, the process's limits, and
    the app's side that starts, cancels and watches it.
  - **RP1f — Reports in the app:** the explorer's **Reports** and the report's tab.
  - **RP1g — Manual:** the **Reports** chapter, the examples, and the demo note.

  **Exit:** from the Reports tab, a one-source report with parameters runs in the worker under
  its guardrails and writes CSV and Excel with its declared schema.

  **Demo note:** built in #389, #390, #392 to #395 and RP1g. To try it: add a SQLite data
  source named **ledger** with a new file, open `examples/reports/ledger.sql` in its console and
  run it all (a chart of accounts and three months of made-up journal entries). Right-click
  **Reports** at the bottom of the explorer, **Open the reports folder**, copy
  `examples/reports/trial-balance.toml` and `general-ledger.toml` into it, and **Reload**. Open
  **Trial balance**, type `2026-10-01` and `2026-11-01`, and **Run**: the tab shows the run,
  then `trial-balance-2026-10.xlsx` and `.csv` in Downloads (their numbers as numbers, in the
  report's formats) and the preview. Debits and credits both total 309,957.53. To see the
  guardrails, set `max_rows = 3` on the source and run again: the tab names `max_rows`, its
  value and where to raise it, and Downloads keeps the files of the run before. **Cancel**
  stops a run at once, leaving no file.

  Checked: each layer's tests (a schema's types and rounding, 30 kinds of problem in a file, a
  run under each cap, the source on SQLite and on the PostgreSQL test server's timeout, the real
  worker binary finishing, failing, cancelled and timed out, and on Linux under a small memory
  limit, and the tab in kittest with a stand-in worker); the two examples' CSV files match the
  checked-in ones. Not tried here: the app's window with the real worker, by hand (only its
  parts are tested: the worker on the real binary, the tab with a stand-in); Windows beyond CI,
  where the worker's test doesn't run, since it moves `HOME`. Left for later: a Settings page
  for the limits' defaults (RP4), the status bar counting reports' problems, a Job Object on
  Windows (RP2), and the values typed being kept across restarts.
- **RP2 — Several sources** (built, in six layers, 2026-11-02, after RP1): each source's rows loaded into
  DuckDB, a combine step in DuckDB SQL, DuckDB data sources attached read-only, and exact
  decimals from source to file. Planned in
  [Reports](reporting.md#rp2--several-sources). In layers, one PR each:
  - **RP2a — Plan:** RP2's layers, decisions and risks, and this entry. Loaded columns are
    typed by the driver or, exactly, by their values; DuckDB's limits are constants set in
    `[combine]`.
  - **RP2b — The run's DuckDB:** a DuckDB in memory with its limits, tables loaded as text and
    cast to their types, files attached read-only, and the lock-down before a query.
  - **RP2c — The report file:** several sources, `attach` and `[combine]`, read and planned;
    sources opened through a trait; events that name their step.
  - **RP2d — Combining:** types from the driver or the values, sources loaded at the same time
    under their caps, the combine query under DuckDB's limits, into the outputs.
  - **RP2e — The tab:** a line per step with its progress, types and errors.
  - **RP2f — Manual:** the chapter's new sections, the valuation example, and the demo note.

  **Exit:** from the Reports tab, a report with a PostgreSQL source and a DuckDB source,
  combined in DuckDB SQL, writes CSV and Excel with exact decimals inside the worker's limits.

  **Demo note:** built in #398, #399, #401 to #403 and RP2f. To try it: add a PostgreSQL data
  source named **ledger-postgres** on a server you can write to, open
  `examples/reports/valuation-postgres.sql` in its console and run it all (300 made-up trades
  with 18-decimal quantities, in the schema `valuation`). Add a DuckDB data source named
  **prices-duckdb** with a new file, run `valuation-prices.sql` in its console (hourly prices
  for three months), then edit it and tick **Read-only**. Copy `valuation.toml` into the
  reports folder, **Reload**, open **Valuation**, type `2026-10-01 00:00` and
  `2026-11-01 00:00`, and **Run**: the tab shows **Source tx** loading (fold it out to see
  `quantity` typed `DECIMAL(20,18)` from its values), **Source prices** attached, then
  **Combine**, and Downloads gets `valuation-2026-10.xlsx` (values to the cent, as numbers) and
  `.csv` (every value with its 26 places: 109 rows, totalling 118,059,294.34). To see DuckDB's
  limits, set `memory_limit = "1 MiB"` in `[combine]`: the run fails at the combine step,
  naming `memory_limit` and where to raise it.

  Checked: each layer's tests (the run's DuckDB loading 38-digit decimals, attaching read-only,
  locked down, spilling and stopping at its temporary folder's size; 11 new kinds of problem in
  a file; 22 shapes of value typed; two sources combined to the last digit; each of DuckDB's
  limits stopping a run with no file left; a SQLite source beside an attached DuckDB file, and
  on the PostgreSQL test server, `numeric(38,18)` transactions valued at DuckDB prices; the real
  worker combining two sources; the tab's steps in kittest with a stand-in worker), and the
  valuation example's CSV matches the checked-in one, every value the exact product of its
  quantity and price. Not tried here: the app's window with the real worker by hand (as in
  RP1, the worker and the tab are tested apart); attaching a DuckDB file another process has
  open for writing, whose lock error the run turns into advice; the combine step on Windows beyond CI; a
  combine step past a million rows, which RP3's general ledger will run. Left for later:
  declaring a source's column types (RP3's declared columns), a Job Object on Windows, a
  Settings page for the limits' defaults (RP4), and stopping a slow source's statement on the
  server when another source fails first (its connection is dropped instead).
- **RP3 — Lookups and documents** (built, in seven layers, 2026-11-03, after RP2): a source read by the keys
  an earlier source found, in batches, and declared columns for DynamoDB, MongoDB,
  Elasticsearch and Redis sources. Planned in
  [Reports](reporting.md#rp3--lookups-and-documents). In layers, one PR each:
  - **RP3a — Plan:** RP3's layers, decisions and risks, and this entry. A lookup's values go
    into the statement as literals of its language, in batches of at most 100 (PartiQL, CQL)
    or 1,000; sources without SQL declare their columns.
  - **RP3b — Parameters in every language:** `:name` parameters, literals and lists in each
    query language, and Extended JSON's values read as plain values.
  - **RP3c — The report file:** `lookup` and a source's `columns` read and planned, sources on
    every engine, and the rounds sources run in.
  - **RP3d — Running lookups and documents:** declared columns from rows and documents, a
    lookup's batches under the source's limits, and sources in any language in the engine.
  - **RP3e — The tab:** a source waiting for another, and its batches.
  - **RP3f — The four reports:** the trial balance, general ledger, valuation and cost basis
    under `examples/reports/`, their data's scripts, and their checked-in files compared.
  - **RP3g — Manual:** the chapter's new sections, and the demo note.

  **Exit of the first iteration:** four reports in the shape of accounting software's run on
  synthetic data and match their checked-in output: a trial balance with subtotals, a general
  ledger past a million rows, a valuation across PostgreSQL, DynamoDB and DuckDB, and FIFO cost
  basis with realised gains.

  **Demo note:** built in #407, #408, #410 and #412 to #414, and RP3g. To try it, make the
  examples' data as the manual's **Reports** chapter says under *The four examples*: the
  SQLite **ledger**, the MongoDB **crm** (`ledger-counterparties.js`), the PostgreSQL
  **ledger-postgres**, the DynamoDB **assets-dynamodb** (create the table
  `valuation_assets` first, then run `valuation-assets.partiql`) and the read-only DuckDB
  **prices-duckdb**. Copy the four reports into the reports folder and **Reload**. Run
  **Trial balance** for `2026-10-01` to `2026-11-01`: a subtotal per kind of account, and a total
  of 309,957.53 on both sides. Run **General ledger** for the same month: **Source entries**
  loads 246 entries, **Source counterparties** says *waiting for entries*, then reads 19
  counterparties in two batches of at most ten (fold it out: its columns are marked
  *declared*), and the CSV has each entry's counterparty and country, *unknown* for Gum Garden
  Centre. Run **Valuation** and **Cost basis and realised gains** for `2026-10-01 00:00` to
  `2026-11-01 00:00`: the assets are read from DynamoDB by key (one batch of three), SOL's chain
  is *unknown*, and the cost basis lists 45 lot matches whose gains you can check by hand
  against the valuation of every trade. To see the cost guard, change the valuation's lookup
  to `WHERE "symbol" IN :asset_ids`: the run stops at **Source assets**, since that would scan
  the table.

  Checked: each layer's tests (parameters and literals in each language; 19 new kinds of
  problem in a file; batches, empty lookups, caps and the deadline across batches, documents
  into declared columns, in memory; a lookup on DynamoDB Local by partition key and one refused
  by the cost guard; declared columns from the MongoDB test server; the tab's wait and batches
  in kittest), the four examples matching their checked-in files, the cost basis matching
  FIFO worked out one trade at a time in Rust, and, by hand with `--ignored`, the general
  ledger on 1,100,000 entries (3 minutes in a debug build): every row written, a second Excel
  sheet, each account's closing balance its sum. Not tried here: the app's window with the
  real worker by hand (the worker and the tab are tested apart, as in RP1 and RP2); a real AWS
  account, whose `IN` limit DynamoDB's documentation doesn't state (DynamoDB Local's is 100);
  Elasticsearch and Redis sources beyond their parameters and literals, which no example
  reads. Left for later: `if_invalid` on a source's columns, several lookups on one source, and
  a program step, which the cost basis turned out not to need.
- **RP4 — Metrics** (built, in six layers, 2026-11-03, after RP3): each run's steps kept in the history,
  the last runs compared side by side in the report's tab with the step that dominates marked,
  hints for a source that reads far more than the report writes and a combine step that
  spills, and a Settings page for the limits' defaults. Planned in
  [Reports](reporting.md#rp4--metrics). In layers, one PR each:
  - **RP4a — Plan:** RP4's layers, decisions and risks, and this entry. Runs go in a
    `report_runs` table of `history.sqlite`, written by the app when a run ends, the newest 20
    of each report kept; DuckDB's peaks come from its profiler.
  - **RP4b — What a run measures:** DuckDB's peak memory and spill after the combine step, and
    each output's time, in the worker's events.
  - **RP4c — Run history:** the `report_runs` table, the engine's commands for it, and each run
    recorded when it ends.
  - **RP4d — Runs side by side:** the tab's **Runs** section, the step that dominates, the two
    hints, and clearing a report's runs.
  - **RP4e — Settings › Reports:** the limits' defaults and the runs kept, in `settings.toml`'s
    `[reports]`, sent to the worker with each run.
  - **RP4f — Manual:** the chapter's new sections, and the demo note.

  **Exit:** a report run twice shows both runs side by side with each step's time, the step
  that dominates marked, and the spill hint on a combine step past its memory limit; the
  limits' defaults change in Settings.

  **Demo note:** built in #426, #427 and #429 to #431, and RP4f. To try it: make the SQLite
  **ledger** as RP1's note says, copy `examples/reports/trial-balance.toml` into the reports
  folder, and run **Trial balance** for `2026-10-01` to `2026-11-01` twice. Under the last run,
  **Runs** has two columns, each with its start, *finished*, its time, the two dates, and a row
  for **Source balances** and each of the two outputs (hover over a cell for its bytes and time
  to the first row); when both runs agree on the step that took the most time, a line under the
  table names it. To see the hints, add this report beside it and run it:

  ```toml
  [report]
  name = "Big sort"

  [[source]]
  id = "numbers"
  data_source = "ledger"
  query = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 20000) SELECT i FROM n"

  [combine]
  query = "SELECT (SELECT count(*) FROM numbers) AS numbers, max(rn) AS sorted FROM (SELECT row_number() OVER (ORDER BY hash(range), repeat('x', 100) || range) AS rn FROM range(1000000))"
  memory_limit = "64 MiB"
  threads = 2

  [[output]]
  format = "csv"
  file = "big-sort.csv"
  ```

  Hover over its **Combine** cell: about 190 MB spilled, beside DuckDB's peak memory. Two hints
  follow the table: **Source numbers** read 20,000 rows for 1 written, and **Combine** spilled to
  disk past its `memory_limit`. Open **View › Settings… › Reports** and set **Memory before
  spilling to disk** to 4 GiB: `settings.toml` gets `[reports]`, and the big sort still spills,
  since its file sets its own `memory_limit`. Set `max_rows = 10` on the trial balance's source
  and run it: under the error, a link opens **Settings › Reports**. **Clear history** empties
  **Runs** after asking.

  Checked: each layer's tests (DuckDB's profiler read after a query, locked down, with a spill
  and without; a combine step's peaks in its event and each output's time; older events still
  read; runs read back with every number, the newest kept per report, cleared, a version 2
  history migrated; the engine's record, list and clear; a run's record for each way it ends,
  and a finished run in `history.sqlite` from the tab; each step's own time, the dominant step,
  both hints' thresholds; two runs side by side in kittest; `[reports]` read, written and
  refused; a file's limits winning over changed defaults; the real worker under a request's
  defaults; the Settings page saving a default the next run's request carries), and the big
  sort above through the real worker binary (20,000 rows read, 187 MB spilled, 134 MB peak
  memory). Not tried here: the app's window with the real worker by hand (the worker and the tab
  are tested apart, as in RP1 to RP3); the profiler on Windows beyond CI; the hints on the four
  examples' real data, which reads less than the source hint's 10,000 rows (only the general
  ledger's slow test reads more, and it writes as many). Left for later: a switch to silence a
  hint on a report that reads more than it writes on purpose, the run's error saying whether a
  limit came from the file or from Settings, runs kept when a report's file is renamed, a
  picture of **Runs** in the manual, and MCP clients running reports, which RP4's numbers may now
  inform. All five were built with RP5, as RP4g to RP4j and RP7 (below).
- **RP5 — PRQL, and the track finished** (built, in twelve layers with RP7, 2026-11-04, after
  RP6): the combine step in
  PRQL, compiled to DuckDB SQL by `prqlc` and shown in the tab, the run's details and the command
  line; and what RP4 and RP6 left for later, as layers of their own. Planned in
  [Reports](reporting.md#rp5--prql-and-the-track-finished). In layers, one PR each:
  - **RP5a — Plan:** RP5's layers, decisions and risks, `prqlc`'s cost (5.9 MB a binary, about
    40 s of a release build's processor time), and this entry.
  - **RP5b — PRQL:** `prql` in `[combine]` read and compiled when the file is read, `$name`
    parameters bound, errors pointing into the PRQL.
  - **RP5c — The compiled SQL, shown:** in the tab, the combine step's line, and `dbrover report
    run`'s `started` event and combine errors.
  - **RP4g — Quiet hints:** hint ids and `[report] quiet_hints`.
  - **RP4h — Where a limit came from:** the file or Settings › Reports, in the run's error.
  - **RP4i — Renaming a report:** **Rename…** in the explorer, its runs moved with it.
  - **RP6g — A run's origin:** the app, the command line or MCP, in the history and the Runs
    table.
  - **RP6h — `dbrover report list`.**
  - **RP6i — A live progress line:** `dbrover report run --progress` on a terminal.
  - **RP6j — The worker dies with its command:** Linux's parent-death signal, and a worker that
    stops when nobody reads its events.
  - **RP4j — MCP clients running reports:** `list_reports`, and `run_report` behind a project
    permission off by default.

  **Exit:** a report whose combine step is PRQL runs from the tab, the command line and an MCP
  client, its compiled SQL shown in each; its runs say where they came from, survive a rename,
  and can silence a hint.

  **Demo note:** built in #469 to #479, and RP7. To try it: make the SQLite **shop** from
  `examples/reports/shop.sql` as the manual's "Your first report" says, and copy
  `sales-by-week.toml` and `sales-by-category.toml` into the reports folder. Open **Sales by
  week**: under its parameters, **Combine SQL, compiled from PRQL** folds out the SQL its PRQL
  became, with `:since` where the PRQL says `$since`. Run it for `2026-10-01` to `2026-11-01`:
  20 rows, a week and a category each, whose net amounts add up to 68,435.76, as Sales by
  category's total does. Leave out the comma after `net = sum amount` in the file and
  **Reload**: the tab says *[combine]: prql, line 9, column 5: expected new line or something
  else, but found average*, the line under it with a caret. Put it back. Then, in a terminal:

  ```bash
  dbrover report list
  dbrover report run sales-by-week -p since=2026-10-01 -p until=2026-11-01 -o /tmp/sales --progress
  ```

  The list names both reports with their parameters. `--progress` keeps a live line while a
  step reads, about once a second, so a run this small ends before it shows; the tab's **Runs**
  lists the run *from the command line*. Set `max_rows = 10` on the source:
  "It stopped at max_rows = 10 rows, set in the [[source]] "lines" of the report's file". Take
  it out and add `[reports]` with `max_rows = 100` to `settings.toml`: "…the default in Settings ›
  Reports, since the report's file doesn't set it", with a link there. Right-click
  the report, **Rename…**, `weekly-sales`: its runs are still listed. On the Big sort of RP4's
  note, add `quiet_hints = ["source-reads-more"]` to `[report]`: that hint gives way to *1 hint
  is silenced by the file's quiet_hints*. Last, put **shop** in a project, allow MCP and **Run
  reports** on its page, and ask an MCP client to list the reports and run Sales by week for
  October: the files land in Downloads, and the run is listed *from MCP*.

  Checked: each layer's tests (PRQL compiled and its parameters bound, a `$` in a string left
  alone, a PRQL combine step writing what its SQL twin writes, its errors placed; the compiled
  SQL in the tab and the run's fold-out in kittest, and numbered under a combine error on the
  command line; hint ids read and refused, a silenced hint in kittest; who set a limit for each
  kind of step, through the real binary with a file's limit and with Settings' default; a report
  renamed in kittest with its runs, and a name taken refused; origins read back from a version 3
  history migrated; `report list` on the real binary in lines and JSON; the live line's text, and
  nothing more through a pipe; a worker whose events' reader closes stopping and removing its
  staging folder, on the real binary; `list_reports` and `run_report` through rmcp's client with
  a stand-in runner, and `run_report` through the real `dbrover mcp` running the shop's report),
  and `sales-by-week.toml` matching its checked-in CSV file. Not tried here: the Linux test of a
  command killed with SIGKILL taking its worker, which runs only in CI's Ubuntu job; the live
  line in Windows' terminals; an MCP client of the user's own, beyond the test client; `prqlc` on
  Windows beyond CI.
- **RP6 — The command line** (built, in six layers, 2026-11-03, after RP4): `dbrover report run`, for
  cron, scheduled tasks and CI: a report by its name in `reports/` or by its path, its
  parameters as `--param name=value`, its files in `--output-dir`, run in the worker with every
  guardrail the app's runs have, and an exit code per outcome. Planned in
  [Reports](reporting.md#rp6--the-command-line). In layers, one PR each:
  - **RP6a — Plan:** RP6's layers, decisions and risks, and this entry. The command reads and
    plans the report itself, then runs it in `dbrover report-worker` through the app's
    `WorkerRun`; exit codes 0 to 6: finished, failed otherwise, the command line, the report or
    its parameters, a source, a step's guardrail, and stopped from outside.
  - **RP6b — Running a report:** the subcommand, its arguments, the settings folder's data
    sources and `[reports]`, the human lines and the exit codes.
  - **RP6c — Stopping:** Ctrl-C, SIGTERM and SIGHUP cancel the run and leave the output folder
    as it was; on Unix the worker has a process group of its own.
  - **RP6d — JSON:** `--json` prints the worker's events.
  - **RP6e — Run history:** a run of a report in `reports/` kept as the app keeps its runs.
  - **RP6f — Manual:** the chapter's section on the command line, with a cron line and a CI
    step, and the demo note.

  **Exit:** from a terminal, `dbrover report run` writes a report's files with its guardrails,
  and its exit code says how it ended; the app's tab lists the run beside its own.

  **Demo note:** built in #437, #438 and #440 to #442, and RP6f. To try it: make the SQLite
  **shop** from `examples/reports/shop.sql` and copy `sales-by-category.toml` into the reports
  folder, as the manual's "Your first report" says, then in a terminal (on a Mac):

  ```bash
  /Applications/DbRover.app/Contents/MacOS/dbrover report run sales-by-category \
    --param since=2026-10-01 --param until=2026-11-01 --output-dir ~/Desktop/sales
  echo $?
  ```

  Standard error says **Sales by category (since = 2026-10-01, until = 2026-11-01)**, **Source
  lines: 246 rows** and **Combine: 13 rows**; standard output lists the two files' paths; the
  code is 0, and the report's tab lists the run under **Runs** when it next opens. Leave out
  `--param until=…`: "until needs a value", code 3. Add `--json | jq -r 'select(.event ==
  "output_written") | .path'` for the paths from the events. Add `max_rows = 10` to the source:
  "It stopped at max_rows = 10 rows…", code 5. Add this report as `slow-count.toml`, run it and
  press Ctrl-C: "Cancelled. No file was written.", code 6, and the output folder as it was.

  ```toml
  [report]
  name = "Slow count"

  [[source]]
  id = "count"
  data_source = "shop"
  query = "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n WHERE x < 1000000000) SELECT max(x) AS x FROM n"

  [[output]]
  format = "csv"
  file = "slow-count.csv"
  ```

  The manual's CI step runs the example from a checkout with a settings folder of its own.

  Checked: each layer's tests (the arguments, the human lines and the exit code for each way a
  run ends, in tables; on the real binary with the examples' SQLite shop, `sales-by-category` by
  name and by path matching its checked-in CSV file, a parameter missing, unknown or of the wrong
  type, a data source that doesn't exist, a failing query, `max_rows` and the run's time limit,
  each with its code and no file left; SIGINT to the process group, SIGTERM and SIGHUP each
  cancelling with no worker left; `--json`'s lines read back as events; finished, failed and
  cancelled runs read back from `history.sqlite`, and none for a run that couldn't start or a
  file outside `reports/`); by hand, each step of this note, Ctrl-C sent to the command's
  process group as a terminal sends it; the manual's CI step's shell, against a local build; a
  PostgreSQL data source whose password command was trusted by hand in `trusted_commands.toml`,
  refused with code 4 before and run after. Not tried here: the command on Windows beyond CI
  (only the command-line cases run there; the runs are Unix-only tests, as the worker's, because
  they move `HOME`); the CI step on a GitHub runner with the `.deb`; a cloud sign-in, or the
  macOS keychain, from cron. Left for later: a live progress line in a terminal, `dbrover report
  list`, marking a run in the history as the command's, and a worker that dies with a command
  killed outright (Linux's parent-death signal). All four were built with RP5, as RP6g to RP6j
  (below).
- **RP7 — Manual** (built, #480, 2026-11-04, with RP5), with the example reports: the
  **Reports** chapter brought up to RP5 (a section on PRQL and the `sales-by-week.toml` example,
  quiet hints, who set a limit, **Rename…**, `report list`, `--progress`, a command killed
  outright, and a picture of **Runs**, rendered by a new screenshot scene), the MCP chapter's
  report tools and **Run reports** permission with its two pictures rendered again, and RP4's to
  RP7's entries here marked built. Planned in [Reports](reporting.md#rp7--manual).

  **Demo note:** open the manual's **Reports** chapter: **Runs** has its picture, four runs side
  by side, the newest *from the command line*; **PRQL** follows **Several sources**; **From the
  command line** has `--progress`, **Listing the reports** and **A command killed outright**;
  "What's next" is gone. The MCP chapter lists `list_reports` and `run_report`, and **Run
  reports** among the permissions. `DBROVER_SCREENSHOTS_ONLY=report-runs cargo test -p
  dbrover-app regenerate_screenshots -- --ignored` renders the picture alone.
- **RP8 — The report's page, and its file edited in it (M)** (built, in nine layers,
  2026-11-05, after RP7): planned in [The report's page and its editor](report-editor.md). The tab laid out as a
  workspace (a toolbar with the report's state and **Run**, the file beside its parameters and
  output, the last run, preview and runs in a panel under them), and the report's TOML edited
  in it with the console's editor: TOML highlighted with each step's SQL or PRQL in its own
  language, problems underlined where they are (TOML syntax, the report's rules, the SQL inside,
  the runs' hints), **Format**, **Save** and **Save and run**, and the file watched for changes
  made elsewhere. **Edit file** no longer opens the browser. No crate new to the lock. In layers,
  one PR each:
  - **RP8a — The plan:** the design and this entry.
  - **RP8b — One code editor:** the console's editor as a module the console and reports share,
    behaviour unchanged.
  - **RP8c — Problems with places:** each report problem with its key path, resolved to a span;
    every TOML syntax error; plan problems beside read problems. The CLI's and MCP's sentences
    unchanged.
  - **RP8d — Highlighting a report:** TOML, and each step in its own language.
  - **RP8e — The page:** toolbar, editor and side panel, run panel, saving, **Save and run**,
    and the platform's opener for **Open in another app** and the written files.
  - **RP8f — Live problems:** inline, in the side panel and the chip; hints with **Quiet this
    hint**.
  - **RP8g — Format:** TOML layout and the SQL steps, checked to mean the same.
  - **RP8h — Changes on disk:** report files watched, W6's banner, a check before writing.
  - **RP8i — Manual,** two new pictures and the demo note.

  Built in #484, #487, #490, #491, #494, #496, #499, #500 and RP8i; what was built differently is
  in the design's [As built](report-editor.md#as-built).

  **Demo note:** add the SQLite **shop** and `sales-by-category.toml` as the manual's
  [Your first report](../book/src/reports.md#your-first-report) says, and click the report. Its
  file shows beside its parameters, the source's SQL highlighted as SQLite's and the combine's
  as DuckDB's. Type `shops` for `data_source`: within half a second it is underlined, the
  toolbar says *1 problem* and **Run** is off; put it back. Add `sheet = 2` under the CSV output
  and the side panel lists it by line; click it to go there. Indent a few keys and click
  **Format** (⌥⌘L): the file is laid out and its SQL formatted, unsaved. **Run** now reads **Save
  and run**: it saves, then runs. Change the file in another editor while the tab is clean and
  the change shows; type in the tab, change it again outside, and the bar offers **Reload** or
  **Keep mine**. **⋯ › Open in another app** opens a text editor, not the browser. `cargo test -p
  dbrover-app regenerate_screenshots -- --ignored` with `DBROVER_SCREENSHOTS_ONLY=report-page,
  report-problems,report-runs` renders the manual's three pictures.

  **Exit:** `sales-by-category` opens with its SQL highlighted in each step's dialect; `sheet = 2`
  in an output is underlined within half a second and turns **Run** off; **Format** gives the
  example back byte for byte; **Save and run** writes and runs it; a change made in another
  editor shows in a clean tab and raises the banner in an unsaved one.

Reports over sources of terabytes, and tools to see and tune a report's performance: planned in
[Reports at scale](reports-at-scale.md); RS1 built on 2026-11-09, RS2 and RS3 on 2026-11-10, RS4 on 2026-11-11, RS5 on 2026-11-12, the rest not scheduled. Terabytes stay in their
engines; the desktop combines reduced results. The tooling comes first, so the rest is chosen by
measurement.

- **RS0 — The plan:** [Reports at scale](reports-at-scale.md) and these entries.
- **RS1 — Seeing a run (M):** built on 2026-11-09, in one stack of seven layers; what today's
  code changed in the plan is in
  [RS1 against today's code](reports-at-scale.md#rs1-against-todays-code), and the baseline
  numbers in [Benchmark](reports-at-scale.md#benchmark):
  - **RS1a — The plan:** built; RS1's decisions and risks against the code as of 0.31.0.
  - **RS1b — The run profile:** built; `at_ms` on every event, each source's phases (connect,
    until the first row, the rest, loading, typing), the combine's wait on DuckDB, the limits
    and machine in `started`, the worker's peak memory (`getrusage` through `nix`), kept in
    `report_runs` (each step's entry, and a new `profile` column, schema 6).
  - **RS1c — The timeline:** built; the tab's **Profile**, a lane a step split into phases, a
    round's wait hatched, and the bottleneck on the run's critical path.
  - **RS1d — Live progress:** built; each step's pace and what it mostly does, every second
    (also while waiting for a first row), in the tab and on `--progress`'s line.
  - **RS1e — Hints as rules:** built; `slow-first-row`, `load-bound`, `many-batches`,
    `round-wait`, `writer-bound` and `near-limit` beside RP4's two, each silenced by
    `quiet_hints`, each placed on the table of the file it is about.
  - **RS1f — Comparing runs:** built; **Compare** in the tab, the runs table's slower-than-usual
    mark, `--profile`, `dbrover report runs` and `dbrover report compare`.
  - **RS1g — Manual, demo note and benchmark:** built; the manual's
    [A run's profile](../book/src/reports.md#a-runs-profile), [Comparing two
    runs](../book/src/reports.md#comparing-two-runs) and [Runs and
    profiles](../book/src/reports.md#runs-and-profiles), one new picture, and an ignored
    benchmark test.

  **Exit:** a slow run shows, without guessing, which source or step held it and why: the
  Profile's sentence names the step on the critical path and its phase (*Source lines held the
  run longest: 1.2 s of 2.0 s, 73% of it waiting on SQLite for its first row*), and the hints
  say what to change.

  **RS1 demo note:** add the SQLite **shop** and `sales-by-category.toml` as the manual's [Your
  first report](../book/src/reports.md#your-first-report) says, and run the report twice from its
  tab. **Profile** draws the newest run: a lane for `lines`, the combine step and each file,
  each bar in phases, and over them the sentence naming the step that held the run; hover a
  stretch for its time. **Compare** sets the two runs side by side, every number *same* or
  close; change `since` and run again, and pick the new run: `rows` changes and **Parameters
  that differ** names `since`. Edit the file (a comment will do), run again, and **Compare** says
  the file changed. For a slow source, point a report at a PostgreSQL table with
  `SELECT pg_sleep(6), * FROM …` (or any query that keeps the server busy): while it runs, its
  line says *waiting on PostgreSQL (100%)*; afterwards **Profile** names it as waiting for its
  first row, and **Past runs** shows the `slow-first-row` hint; `quiet_hints =
  ["slow-first-row"]` silences it. From a terminal: `dbrover report run sales-by-category -p
  since=2026-10-01 -p until=2026-11-01 --progress --profile /tmp/p.json` keeps a live line with
  each step's pace and writes the profile; `dbrover report runs sales-by-category` lists the runs
  with their ids and bottlenecks, and `dbrover report compare sales-by-category <id> <id>` sets
  two side by side. `--json`'s lines each carry `at_ms`. The benchmark, by hand, with the
  repository's PostgreSQL and MySQL up: `set -a; . ./test-servers.env; set +a;
  DBROVER_BENCH_ROWS=1000000 cargo test --release -p dbrover-engine --test report_benchmark --
  --ignored --nocapture`. `cargo test -p dbrover-app regenerate_screenshots -- --ignored` with
  `DBROVER_SCREENSHOTS_ONLY=report-profile` renders the manual's new picture.
- **RS2 — Explaining a report (M):** built on 2026-11-10, in one stack of seven layers; what
  today's code changed in the plan is in
  [RS2 against today's code](reports-at-scale.md#rs2-against-todays-code). Each source's plan
  and estimated cost before a run, the combine's DuckDB plan in W10's view, bytes scanned on the
  engines that report them, and hints for unused columns and filters or aggregates that belong
  in a source:
  - **RS2a — The plan:** built; RS2's decisions against the code as of RS1's merge.
  - **RS2b — DuckDB's plans:** built; `dbrover-plan` reads DuckDB's `EXPLAIN (FORMAT JSON)` and
    the profiler's operator tree (`DuckDbJson`), which the run's workspace keeps after the
    combine query (`Workspace::profile`, `Workspace::explain`).
  - **RS2c — The combine's plan in the Profile:** built; the plan in `combine_done` and the
    history, drawn in W10's view; each source's loaded columns and their bytes kept; the data
    funnel with the rows the combine's scans passed on.
  - **RS2d — Explain report:** built; the tab's **Explain** and `dbrover report explain`, in the
    worker: each source explained by its engine (W10's formats, DuckDB, and a new reader of
    ClickHouse's `EXPLAIN json = 1, indexes = 1`), the combine over empty tables, and the cost
    guard's estimate beside each source's limit.
  - **RS2e — Plan-based hints:** built; `unused-columns`, `filter-one-source` and
    `aggregate-one-source`, from a run's plan and from **Explain**'s.
  - **RS2f — Bytes scanned:** built; ClickHouse (its summary, when complete), BigQuery, Athena
    and Trino, in the history and the funnel, and the `scanned-more` hint.
  - **RS2g — Manual and demo note:** built; the manual's [Explaining a
    report](../book/src/reports.md#explaining-a-report) and [Explaining from the command
    line](../book/src/reports.md#explaining-from-the-command-line), the funnel and plan in [A
    run's profile](../book/src/reports.md#a-runs-profile), and four hints.

  **Exit:** a report's sources and combine are explained before it runs, and its hints name the
  columns and filters to move: **Explain** on a report whose combine reads a source's table with
  `WHERE region = 'EU'` and leaves a wide column unread says *The combine step filters the rows of
  source orders as it reads them: region='EU'* and *never reads the column memo of source
  orders*, before any run of it on a source declaring its columns, and after its first run
  otherwise.

  **RS2 demo note:** with the SQLite **shop** and `sales-by-category.toml` from the manual's
  [Your first report](../book/src/reports.md#your-first-report), click **Explain**: the source's
  statement with its dates written in and SQLite's `EXPLAIN QUERY PLAN`, then *the combine step
  isn't explained* until the report has run once. Run it, then **Explain** again: DuckDB's plan
  of the combine step over empty tables. **Profile** now shows the data funnel (rows returned,
  rows the combine's scan passed on) and the combine's plan; select its scan for the columns it
  read. Add `WHERE category = 'Books'` to the combine query and run: **Past runs** shows
  `filter-one-source` once the source returns 10,000 rows or more (a larger shop, or
  `quiet_hints` to try silencing it). For bytes scanned, point a source at ClickHouse from the
  repository's Docker Compose file (`SELECT * FROM numbers(1000)`): the funnel's *Scanned* says
  8.0 KB. From a terminal: `dbrover report explain sales-by-category -p since=2026-10-01 -p
  until=2026-11-01` prints the same, `--json` one object. Not checked against a real BigQuery,
  Athena or Trino account: their bytes come from the job statistics C3 and C4 already read.
- **RS3 — Larger than memory on one machine (M):** built on 2026-11-10, in one stack of six
  layers; what today's code changed in the plan is in
  [RS3 against today's code](reports-at-scale.md#rs3-against-todays-code). The run's DuckDB on
  a file, typed loading without the text copy, Parquet outputs written by DuckDB, a disk budget,
  a stall timeout, and keeping the machine awake:
  - **RS3a — The plan:** built; RS3's decisions against the code as of RS2's merge, with
    `allowed_directories` checked against DuckDB 1.5.6.
  - **RS3b — A work folder:** built; the run's DuckDB on a file in a work folder of its own
    (`report-runs` in the data folder, or Settings › Reports' **Work folder**), `max_disk`, and
    the disk's free space, which the app's watchdog measures each second.
  - **RS3c — Typed loading:** built; tables made with the types known before the first row,
    each page appended as one Arrow batch of text, only the other columns rewritten, and a
    queue of four pages between a source's reader and its loader.
  - **RS3d — Parquet outputs:** built; written by DuckDB's `COPY` from the run's database, the
    other outputs reading them back, with `allowed_directories` set to the staging folder.
  - **RS3e — Long runs:** built; `stall_timeout`, from the worker's processor time on each
    event, and keeping the machine awake with `caffeinate` or `systemd-inhibit`.
  - **RS3f — Manual and demo note:** built; the manual's [Memory and
    disk](../book/src/reports.md#memory-and-disk), [Long runs](../book/src/reports.md#long-runs)
    and [Parquet files](../book/src/reports.md#parquet-files), RS1g's benchmark again on the
    typed path, and the exit test.

  **Exit:** a slow test loads 100 million generated rows across two sources, combines them past
  `memory_limit` and writes Parquet, inside `max_disk`, with peak memory within the computed
  bound: `crates/dbrover-app/tests/report_at_scale.rs`, through the real worker, passes: 100,000,000 rows, joined and sorted past a 1 GiB
  `memory_limit` (4.1 GiB spilled) into 50,000,000 rows of Parquet, the run's folders at
  5.3 GiB of a 40 GiB `max_disk`, the worker at 1.73 GiB of a 2.07 GiB bound (the numbers are
  in [Benchmark](reports-at-scale.md#rs3s-exit-test)). Run it with `cargo test -p dbrover-app
  --test report_at_scale -- --ignored --nocapture` (`--release` loads faster); RS1g's benchmark, rerun on the
  typed path, is beside its baseline there too.

  **RS3 demo note:** add a DuckDB data source **in memory**, named `generated`, and save this
  as `reports/generated.toml`:

  ```toml
  [report]
  name = "Generated"
  stall_timeout = "5m"
  max_disk = "20 GiB"

  [[source]]
  id = "events"
  data_source = "generated"
  query = """
  SELECT range AS id, CAST(range % 100000 / 100 AS DECIMAL(18,2)) AS amount,
         'label ' || (range % 1000) AS label
  FROM range(20000000)
  """
  max_rows = 20000001
  max_bytes = "4 GiB"

  [combine]
  query = "SELECT label, count(*) AS n, sum(amount) AS total FROM events GROUP BY label ORDER BY label"
  memory_limit = "512 MiB"

  [[output]]
  format = "parquet"
  file = "generated.parquet"

  [[output]]
  format = "csv"
  file = "generated.csv"
  ```

  **Run** it. While it loads, `report-runs/` in DbRover's data folder holds the run's
  `workspace.duckdb` and `spill/`; both go when it ends. The source's columns load as
  `BIGINT`, `DECIMAL(18,2)` and `VARCHAR`, and the folder holds `generated.parquet` beside a
  CSV of the same 1,000 rows, read back from it. After two minutes, `pmset -g assertions` on
  macOS lists `caffeinate`, and `systemd-inhibit --list` on Linux a DbRover inhibitor, until the
  run ends. Set `max_disk = "100 MB"` and run again: it stops at `max_disk`, its folders gone.
  Settings › Reports has **A run without progress for**, **Keep the computer awake**, **Disk a
  run may use** and **Work folder**. From a terminal, `dbrover report run generated` does the
  same. Not checked on Windows, where `max_disk` alone bounds a run and nothing keeps it awake.
- **RS4 — Partitions (M):** built on 2026-11-11, in one stack of seven layers; what today's
  code changed in the plan is in
  [RS4 against today's code](reports-at-scale.md#rs4-against-todays-code). A source read in
  ranges of time or key, some at once, and a run combined and written one range at a time:
  - **RS4a — The plan:** built; RS4's decisions against the code as of 0.32.0.
  - **RS4b — A partitioned source:** built; `partition` on a source, its ranges bound as
    `:part_from` and `:part_to`, read one after another into its table, its `timeout` per
    range, `max_rows_per_part`, and the cost guard judging the whole period first.
  - **RS4c — Ranges at once:** built; `parallel`, each range's numbers in a `part_done` event
    and the history, and *month 7 of 12* in the tab and on `--progress`.
  - **RS4d — A partitioned run:** built; `[report] partition`, a DuckDB a range, outputs a file
    per range or appended (CSV and Excel), every file put in place at the end, the history
    summing each step over its ranges.
  - **RS4e — Appended Parquet:** built; a part a range, joined in order by DuckDB at the end.
  - **RS4f — Range skew:** built; ranges as bars and a strip of marks in the Profile, and the
    `range-skew` hint.
  - **RS4g — Manual, demo note and the exit test:** built; the manual's
    [Partitions](../book/src/reports.md#partitions), and a second ignored test in
    `report_at_scale.rs`.

  **Exit:** a year of generated events, read by month, writes a Parquet file per month with the
  combine's memory that of one month: `crates/dbrover-app/tests/report_at_scale.rs`'s
  `writes_a_year_of_events_a_month_at_a_time_in_a_months_memory`, through the real worker,
  passes: 31,536,000 events in twelve monthly statements, twelve Parquet files, each month's
  DuckDB at 236 to 254 MiB against 250 MiB for January alone, and the worker at 256 MiB against
  255 MiB (the numbers are in [RS4's exit test](reports-at-scale.md#rs4s-exit-test)). Run it
  with `cargo test -p dbrover-app --test report_at_scale writes_a_year -- --ignored
  --nocapture`, about six minutes in a debug build; `DBROVER_RS4_EVERY_SECONDS=60` makes it
  seconds' work.

  **RS4 demo note:** with the in-memory DuckDB data source `generated` of RS3's demo note, save
  this as `reports/events-by-month.toml`:

  ```toml
  [report]
  name = "Events by month"
  params = { since = "date", until = "date" }
  partition = { from = ":since", to = ":until", every = "1 month" }

  [[source]]
  id = "events"
  data_source = "generated"
  query = """
  SELECT range AS id, make_timestamp(range * 1000000) AS ts,
         'customer ' || (range / 60 % 50) AS customer
  FROM range(CAST(epoch(CAST(:part_from AS TIMESTAMP)) AS BIGINT),
             CAST(epoch(CAST(:part_to AS TIMESTAMP)) AS BIGINT), 60)
  """
  max_rows = 3000000

  [combine]
  query = """
  SELECT customer, date_trunc('day', ts) AS day, count(*) AS events
  FROM events GROUP BY ALL ORDER BY day, customer
  """

  [[output]]
  format = "parquet"
  file = "events-{part_from:%Y-%m}.parquet"

  [[output]]
  format = "csv"
  file = "events.csv"
  ```

  **Run** it with `since` 2025-01-01 and `until` 2026-01-01. The combine step's line says
  *month 3 of 12* as it goes; the folder gets `events-2025-01.parquet` to
  `events-2025-12.parquet` and one `events.csv` with every month's rows under one header, all
  put in place at the end. **Past runs** shows each step added up over the months, and
  **Profile** a bar a month on each lane with a strip of marks under it; hover one for its
  bounds. Change `events.csv` to `events.parquet` for one Parquet file of the year, joined from
  the months. For a partitioned source instead, move `partition` from `[report]` into the
  `[[source]]` with `parallel = 3`, and name the Parquet file `events.parquet`: the source's line
  says *months 1–3 of 12* while three are read, and the run's summary *12 ranges*.
  `max_rows_per_part = 44000` stops it at January, the first month of 31 days, naming the
  range. For `range-skew`, make July far heavier than the other months, with
  `CASE WHEN :part_from = '2025-07-01' THEN 1 ELSE 60 END` as `range`'s step: once July takes
  ten seconds or more (a debug build, or a larger year), **Past runs** names it, and the
  Profile's July bar is the long one. From a terminal, `dbrover report
  run events-by-month -p since=2025-01-01 -p until=2026-01-01 --progress` shows *Month 3 of 12*
  on its line and prints a line a range. Not checked on Windows, where the worker's memory isn't
  measured, nor against a real warehouse's cost guard over several ranges.
- **RS5 — Resume (M):** built on 2026-11-12 but for kept jobs and incremental sources, in one
  stack of eight layers; what today's code changed in the plan is in
  [RS5 against today's code](reports-at-scale.md#rs5-against-todays-code). Large runs keep a
  work folder and resume after a crash or a kill from the last finished range or source; pause;
  `:as_of`:
  - **RS5a — The plan:** built; RS5's decisions against the code as of RS4's merge.
  - **RS5b — Finished ranges keep their files:** built; a range's own files in place at its
    end; appended outputs, charts and the preview written at the end from each range's kept rows.
  - **RS5c — The manifest and kept work folders:** built; units recorded as they end,
    `resumable_above`, kept folders marked in the history, their expiry and total.
  - **RS5d — Resuming a partitioned run:** built; `--resume <run id>` and `--from-scratch`, the
    manifest checked against the report, finished ranges skipped.
  - **RS5e — Resuming the combine's sources:** built; a kept workspace's finished sources read
    no more. A partitioned source is read again whole.
  - **RS5f — In the app:** built; **Resume**, **Pause** and **Discard**, and their settings.
  - **RS5g — `as_of`:** built; `:as_of` in every query, kept across a resume. Reopening a job
    engine's kept job is left for later.
  - **RS5h — Incremental sources:** not built; `incremental` and the cache in `report-cache/`
    wait for a report that needs them.
  - **RS5i — Manual, demo note and the exit test:** built; the manual's
    [Stopping and resuming](../book/src/reports.md#stopping-and-resuming), and a third ignored
    test in `report_at_scale.rs`.

  **Exit:** a run whose worker is killed in its seventh range resumes, reads ranges 7 to 12
  only, and writes files equal to an uninterrupted run's:
  `crates/dbrover-app/tests/report_at_scale.rs`'s
  `resumes_a_year_of_events_killed_in_its_seventh_month` passes: killed in July after 142 s,
  resumed in 146 s reading July to December's 15,897,600 events, and thirteen files byte for
  byte those of the uninterrupted run (309 s). Run it with `cargo test -p dbrover-app --test
  report_at_scale resumes_a_year -- --ignored --nocapture`, about ten minutes in a debug build.

  **RS5 demo note:** with RS4's `events-by-month` report (above), add `resumable_above = "1 MiB"`
  to its `[report]` and **Run** it over 2025. Once *month 3 of 12* shows, press **Pause**: the
  tab says *Stopped. What it finished is kept*, the folder has the first months' Parquet files,
  and **Resume** shows beside **Run**, its hover naming the run and its finished ranges. Press
  **Resume**: the combine step's line starts at month 3 or 4, **Past runs** shows the new run
  carried on from the paused one, and the folder ends with every month's file and one
  `events.csv`. **Discard**, on another paused run, removes what it kept. From a terminal,
  `dbrover report run events-by-month -p since=2025-01-01 -p until=2026-01-01` stopped with
  Ctrl-C prints *Kept the run's work folder*, `dbrover report runs events-by-month` says
  *--resume N carries on from where it stopped*, and `dbrover report run events-by-month
  --resume N` prints *Resumed: 3 ranges of 12 finished before*. Not checked on Windows or
  Linux, nor against a warehouse.
- **RS6 — Columnar sources:** Arrow batches from engines that give them (DuckDB, ClickHouse,
  then C4 to C6), appended to DuckDB without text; ADR 0007. Before C5 and C6, whose services
  answer in Arrow. C3 started first (2026-11-05) and delivers rows as text: Athena's and
  Trino's APIs give no columnar answer, and their large results reach a report as files,
  through RS7's handoff ([C3's note](cloud-data.md#rows-and-columnar-batches)). C4 delivers
  rows as text too; BigQuery's Storage Read API, billed apart and over gRPC, can later answer
  `next_batch` for large results ([C4's note](cloud-data.md#rows-and-columnar-batches-in-c4)).
  Built on 2026-11-13, in one stack of six layers; what today's code changes in the plan is in
  [RS6 against today's code](reports-at-scale.md#rs6-against-todays-code). In layers, one PR
  each:
  - **RS6a — The plan:** built; RS6's decisions against the code as of RS5's merge, and
    [ADR 0007](adr/0007-arrow-on-bulk-paths.md).
  - **RS6b — Batches in `dbrover-core`:** built; `BatchCursor`, `ResultCursor::batches`,
    `Connection::execute_for_batches` and the bulk types.
  - **RS6c — Loading a batch:** built; the workspace appends a batch; a source's table typed from its
    batches' schema, text columns by their values; `columnar = false`.
  - **RS6d — DuckDB's batches:** built; a DuckDB source with a query read as Arrow chunks.
  - **RS6e — ClickHouse's `ArrowStream`:** built; `arrow-ipc`, the query described and its non-bulk
    columns sent as text.
  - **RS6f — Manual, benchmark and the exit:** built; ClickHouse in RS1g's benchmark, the *columnar*
    rows, and the manual.

  **Exit:** the RS1 benchmark shows the columnar path ahead of the text path on ClickHouse, and
  the four accounting examples still match to the last digit. Met: ClickHouse's columnar run
  of 10,000,000 rows took 4.87 s against 8.32 s on the text path (2.06 against 1.20 million rows
  a second), DuckDB's 2.23 s against 8.97 s
  ([RS6's columnar path](reports-at-scale.md#rs6s-columnar-path)), and `report_examples.rs`
  passes against the Compose file's servers.

  **RS6 demo note:** with ClickHouse from the Compose file as a data source `ch`, a report whose
  `[[source]]` reads `SELECT number AS id, toDecimal64(number / 100, 2) AS amount,
  toDateTime('2026-01-01 00:00:00') + number AS at FROM numbers(10000000)` into a `[combine]`
  that sums it: **Run** it, then add `columnar = false` to the source and run again. The CSV
  files are the same; the Profile shows the first run's *loading* and *receiving* well under the
  second's, and the source's columns fold out as `HUGEINT`, `DECIMAL(18,2)` and `TIMESTAMP`
  where the text path made `id` a `BIGINT`. Not checked on Windows or Linux, nor against
  ClickHouse Cloud.
- **RS7 — Lakes and warehouses in the combine:** a lake read in place by the combine step,
  with DuckDB's pruning, and large warehouse results handed over through a bucket the user
  names. Built on 2026-11-15, after C2 and C4, in one stack of six layers: the lake path,
  which is RS7's exit. The handoff through a bucket (RS7f, RS7g) was built on 2026-11-16, in a
  stack of its own: it didn't wait for C5, because nothing in its shape is Snowflake's, and
  Athena and BigQuery each have a stand-in to be tried against without an account. Trino has
  no handoff to give — no `UNLOAD`, and a spooled protocol that is a transport rather than
  files in a prefix a report names — so C5's `COPY INTO @stage` and C6's external links each
  land with their own driver. What today's code changes in the plan is in
  [RS7 against today's code](reports-at-scale.md#rs7-against-todays-code). In layers, one PR
  each:
  - **RS7a — The plan:** built; RS7's decisions against today's code, and
    [ADR 0008](adr/0008-a-locked-workspace-reads-a-named-bucket.md), which says what a locked
    workspace may reach.
  - **RS7b — A bucket in the workspace:** built; the extensions a lake needs loaded and the
    bucket's secret made before the lock, and the lock allowing the lake's prefixes and
    nothing else.
  - **RS7c — A lake source in a report:** built; `lake` on a `[[source]]`, a view over its
    path, and Parquet, CSV, JSON, Iceberg and Delta read in place.
  - **RS7d — The cost guard over a lake:** built; the bytes a lake holds, from its files'
    Parquet footers, against the DuckDB data source's new `ask_above_bytes`.
  - **RS7e — Bytes read in the profile:** built; what each lake's scan asked the bucket for,
    from DuckDB's own HTTP log.
  - **RS7f — Handoff, and Athena's result files:** built; `handoff` on a source, the delete
    C2's listers gain, the run folder that says when it started, and Athena's results read
    from S3 instead of paged.
  - **RS7g — BigQuery's `EXPORT DATA`:** built; its shards found by listing the folder the
    report named. Trino has no handoff to give.
  - **RS7h — Manual, demo note and the exit test:** built, for the lake path.
  - **RS7i — The handoff's manual, demo note and status:** built.

  **Exit:** on MinIO in CI, a report joins a PostgreSQL source with a partitioned Parquet lake,
  and the profile shows the lake's bytes read far below its size. Met on 2026-11-15: a report
  joined `rs7_items` in PostgreSQL with a Parquet lake of 240,000 rows laid out by month, and
  read 20,796 of the lake's 212,473 bytes in three requests
  ([RS7's exit test](reports-at-scale.md#rs7s-exit-test)).

  **RS7 demo note:** with MinIO from the Compose file as a DuckDB data source `lake` (the
  bucket `dbrover`, its access key's secret saved), a report whose `[[source]]` reads
  `lake = "sales/year=*/*.parquet"` with `hive_partitioning = true`, joined in `[combine]`
  with a loaded source: **Run** it, then open **Profile**. The lake's step says *a parquet
  lake read in place*, with its address and the bytes and requests its scan made; add
  `WHERE year = 2025` to the combine query and run again, and the bytes fall to one year's.
  Set **Refuse a lake above** to a gigabyte less than the lake and the run stops before it
  reads a row, naming what the lake holds. Not checked on Windows or Linux, nor against S3,
  Google Cloud Storage or Azure Blob Storage themselves.

  **RS7's handoff demo note:** with an Athena data source whose workgroup writes its results
  into the same bucket as a DuckDB data source `lake`, a report whose `[[source]]` reads
  `query = "SELECT …"` with `handoff = { data_source = "lake" }`: **Run** it, then open
  **Profile**, where the source's step says it was handed one file; the rows are the same as
  without the key, and the result file is gone from the bucket when the run ends. Add
  `prefix = "dbrover-tmp/"` and run again: the statement Athena receives is an `UNLOAD` into
  `dbrover-tmp/<report>/run-…/<source>/`, the Profile says how many Parquet shards it read and
  what they held, and the folder is empty afterwards. Kill the run (**Stop**, or the worker)
  between the write and the delete and the files stay; run the report again and they go.
  Checked on macOS against Athena's replayed exchanges with MinIO beside them; not against a
  live Athena or BigQuery account, nor against S3 or Cloud Storage themselves, and not on
  Windows or Linux.
- **RS8 — Reports over MCP:** built on 2026-11-17, in layers RS8a to RS8f. Four read-only
  tools join the `list_reports` that existed, so an assistant asked to make a report faster
  reads what its runs measured instead of guessing: `report_runs` (the kept runs, newest
  first, with the step that held each one and any step slower than its median),
  `report_profile` (one run in full, with the data funnel and the hints its numbers give),
  `compare_report_runs` (two runs side by side) and `explain_report` (the report planned
  without running it, each estimate beside its data source's limit). All four come with
  **Read**: reading what a run measured is not running one, and explaining sends no statement
  that reads data. Three of them read `history.sqlite` directly, which the server already
  opens for its audit log, so they answer with no app running; `explain_report` goes through
  the worker, as `dbrover report explain` does. Each answers the same JSON the command line
  writes, from `dbrover-insight`, a new crate holding the rules over a kept run — the hints,
  the timeline, the funnel, the comparison and the explanation — which both the app and
  `dbrover mcp` now depend on, since no existing crate could depend on `dbrover-store`,
  `dbrover-plan` and `dbrover-report` at once.

  **The decision on MCP clients running reports was already made,** which reading the plan
  against the code found: RP4j answered it with RP5 on 2026-11-04 and built it — `run_report`
  behind the project permission **Run reports**, off by default, its route removed from the
  server entirely where the permission is off. RS8 records the question closed in
  [Reports at scale](reports-at-scale.md#open-questions) and changes nothing about it.

  **Demo note.** Make the SQLite **shop** from `examples/reports/shop.sql` as the manual's
  "Your first report" says, copy `sales-by-week.toml` into the reports folder, and run it two
  or three times for different periods. Switch the project's MCP on but leave **Run reports**
  off, and ask an assistant what the report's runs say: `report_runs` gives the runs,
  `report_profile` the newest one's funnel — 720 rows read, 238 used by the combine, 20
  written — and its bottleneck, `compare_report_runs` the combine's rows up 180% between a
  one-month and a three-month run, and `explain_report` SQLite's plan for the source and
  DuckDB's for the combine, with no `run_report` offered at all.

  **What RS8 doesn't carry** is in
  [RS8's remaining gaps](reports-at-scale.md#rs8s-remaining-gaps): two combines' plans are not
  diffed, a run going on is not visible over MCP, and nothing over MCP resumes or discards a
  kept work folder. Checked against the SQLite shop on macOS with a real settings folder, and
  against a stand-in worker in the tests; not against a live warehouse, where a source's
  estimate comes from the engine's own cost guard, and not on Windows or Linux beyond CI.
- **RS9 — Composing reports:** built on 2026-11-20, in layers RS9a to RS9g, RS9e left out. A
  `[[source]]` can name another report in the folder instead of a data source, and reads that
  report's result — its `[combine]`'s rows, or its one source's rows where it has no combine —
  as the table its id names, with that report's parameters bound to the outer report's or to
  values of their own. A report written once is then used by several reports instead of being
  copied from file to file and drifting, and its result is its contract: the report that reads
  it cannot name its sources, so it can change how it gets its rows without breaking the
  reports built on it. Everything runs in one worker and one DuckDB, each report's sources in a
  schema of their own, the inner combines innermost first once the database is locked.
  `reuse = "24h"` takes a recent result instead of running the report again. Planned against the
  code in [RS9 against today's code](reports-at-scale.md#rs9-against-todays-code), which found
  three things the design had wrong:
  - **DuckDB 1.5.6's lock doesn't freeze `search_path`.** The design has each inner combine on
    a connection of its own, its `search_path` set before the lock froze the settings;
    `lock_configuration` freezes the global settings only, so the combines run one after
    another on the workspace's own connection. Pinned in the workspace's tests, with
    `CREATE TABLE` after the lock and a locked clone still reaching no file.
  - **RS5's result cache was never built.** RS5h is RS5's one unbuilt layer, and its cache
    holds something else, so RS9f carries its own under `report-cache/results/`, swept on the
    same two bounds as a kept work folder.
  - **The examples repeat a result, not an expression.** `battery-cycles`' `metered` common
    table expression is `battery-flows`' whole combine query, which a report source removes;
    what repeats as an expression is one multiplication, in two files. RS9e, shared SQL
    functions, stays out and waits for a third.

  In layers, one PR each:
  - **RS9a — Plan:** built; that section, the layers, and this line. Docs only.
  - **RS9b — The report file:** built; `report` and `params` on a `[[source]]`, read and
    planned, the inner report read and planned in its turn so a problem in it is a problem in
    every report that uses it, and cycles, a depth past four, an inner `[report] partition` and
    two reports attaching different files under one id all refused, naming both reports.
  - **RS9c — Running a report source:** built; each report's sources in a schema named by its
    path, the lock, then each inner combine as `CREATE TABLE … AS` innermost first. Explaining
    a composed report walks the same reports, each making its result over empty tables.
  - **RS9d — The tab and the profile:** built; **Reads** and **Used by** in the tab, each a
    button that opens that report, the inner steps indented in the timeline, and every report
    file's blob id kept in the run's profile.
  - **RS9e — Shared SQL functions:** not built, for the reason above.
  - **RS9f — `reuse`:** built; a result kept as Parquet under `report-cache/results/`, keyed by
    the report's file and its parameters, taken when it is younger than the age, and swept,
    cleared by **Clear history** and ignored by **Run from scratch**.
  - **RS9g — Manual, demo note and the exit test:** built; the manual's
    [A report as a source](../book/src/reports.md#a-report-as-a-source), the example
    `net-by-category.toml`, a demo note, and the exit test below.

  **Exit:** a report built on an example report writes rows that equal a sum over that report's
  own CSV file, and a cycle of two reports is a problem in both files. Met on 2026-11-20:
  `crates/dbrover-engine/tests/report_composed.rs` runs `sales-by-category` on the SQLite shop,
  then `net-by-category`, whose only source is that report's result; each category's net —
  2,606.32, 54,319.98, 8,387.90 and 3,121.56 — equals the subtotal in
  `sales-by-category-2026-10.csv` beside it, and their sum the file's own total of 68,435.76.
  Two reports that read each other are refused in both files, each problem naming both. It runs
  in CI, with no test server.

  **RS9 demo note:** copy `examples/reports/sales-by-category.toml` and `net-by-category.toml`
  into the reports folder with the SQLite **shop** of `shop.sql`, as the manual's "Your first
  report" says, and **Reload**. `net-by-category`'s tab shows **Reads** — *sales is
  sales-by-category* — and no data source of its own; `sales-by-category`'s tab shows **Used
  by**, with *Net sales by category* beside it. **Run** it over October 2026: the tab's steps
  are **Source sales › lines**, **Source sales** and **Combine**, and **Profile** indents the
  first under the second. Break `sales-by-category` — drop a comma from its `columns` — and the
  problem shows in `net-by-category`'s tab too, naming the report it came from. Add
  `reuse = "24h"` to the source and run twice: the second run's Profile marks **Source sales**
  with how old the result it took was, and `report-cache/results/` in the data folder holds one
  Parquet file; **Run from scratch** runs it again. Point the source at a report that reads it
  back and both files refuse to plan. Checked on macOS with a real settings folder, and in CI
  against the SQLite shop; not on Windows or Linux beyond CI, and not against a warehouse,
  where `reuse` is worth the most.

  **What RS9 doesn't carry** is in
  [RS9's remaining gaps](reports-at-scale.md#rs9s-remaining-gaps): the explorer doesn't mark a
  report that others use, shared SQL functions aren't built, and a report read as a source keeps
  no run of its own.

## Version control track

Done: VC3 built with W13 on 2026-11-05, VC2 on 2026-11-07 and VC1 on 2026-11-09. Proposed on
2026-11-04 in [Version control](version-control.md), after looking at how other database tools
use Git. The answer is a small piece: no Git client in the app (Vision keeps that a non-goal),
but the files DbRover writes made safe under Git, a repository's folder of `.sql` files in the
explorer, and schema snapshots Git can keep. It links no Git library and never runs `git`.

- **VC1 — Files that live well in Git (M):** built; planned in
  [Version control](version-control.md#vc1--files-that-live-well-in-git). In layers, one PR
  each:
  - **VC1a — The plan:** the design, this entry and Vision's reworded non-goal; landed with
    the track's proposal. The design fit when VC1 started, so there was no plan PR; VC1b
    recorded the points it made precise.
  - **VC1b — Noticing changes made outside DbRover:** built; every file DbRover rewrites is
    checked before the write (its Git blob id against the one last read or written), so a
    `git pull` while it runs is no longer undone by the next save; data sources and projects
    merge per entry, the settings, consoles and diagrams offer **Reload** or **Keep mine**, and
    the check also runs when the window comes back to the front.
  - **VC1c — Comments and order kept:** built; `data_sources.toml`, `projects.toml` and
    `settings.toml` edited in place with `toml_edit`, so a save changes only its own lines.
  - **VC1d — A `.gitignore` for the history:** built; written when the settings folder is
    created or chosen, never replaced, so `history.sqlite` isn't committed; **Settings ›
    Files** says whether the folder is in Git and offers **Add a .gitignore** when it has none.
  - **VC1e — A report's run names the report's version:** built; the file's Git blob id with
    each run, in the tab (with **Copy** for the `git log --find-object` that finds it, and a
    mark where it changed), `--json`, the command line's first line and the log.
  - **VC1f — Manual:** built; [Keeping your settings in
    Git](../book/src/files.md#keeping-your-settings-in-git) in *Where DbRover keeps its
    files*, and this demo note.

  **Exit:** with the settings folder in Git and DbRover running, `git pull` brings a new data
  source and a changed one; both show once the window is in front, saving a third keeps all
  three and their comments, and `git diff` shows only the third's lines. `git status` doesn't
  list `history.sqlite`. A report run before and after an edit shows two blob ids.

  **VC1 demo note:** built in one stack, VC1b to VC1f. Start DbRover once with a new settings
  folder (`dbrover --config-dir /tmp/vc1`), add two SQLite data sources and quit; the folder
  has a `.gitignore` naming `history.sqlite`. `git init`, `git add -A`, `git commit` there:
  `git status` lists no `history.sqlite`. **Settings › Files** says the folder is in a Git
  repository, with no **Add a .gitignore** (delete the file to see the button). Start DbRover
  on the folder again. In a terminal, add a comment above the first `[[data_source]]`, rename
  the second, add a third by hand, and commit (or make the change in a clone and `git pull`).
  Switch back to DbRover: the explorer shows the renamed and the new data source without a
  restart. Edit the first one's colour and save: `git diff` shows only its `color` line, and
  the comment is still there. Now change `settings.toml` by hand with **View → Settings…**
  closed and switch back: the setting follows. Open **Settings**, change the file again in
  the terminal without switching away (with another editor saving it while DbRover is in
  front), and change a setting: the page says *settings.toml changed on disk*, with **Reload**
  and **Keep mine**. A console in the settings folder with text you haven't saved, and a
  diagram you moved a table in, ask the same way when their file changes underneath; with
  nothing unsaved they follow it. Put `<<<<<<< HEAD` at the top of `data_sources.toml` and
  switch back: the log console says it can't be read, saving a data source fails, and the file
  is left as it is. Run a report from its tab, edit its file, run it again: **Runs** shows two
  versions in its **Version** row, the newer marked as changed; the copy button gives
  `git log --find-object=<id> -- reports/<name>.toml`, which, after committing each version,
  lists the commit of the first. `dbrover report run <name>` prints `, version <id>` on its
  first line, and `--json`'s `started` event has `version`. Departures from the design, each
  recorded in [Version control](version-control.md): the version is the blob id alone, with no
  modification time; data sources and projects re-read before every save, changed or not;
  saves of a document whose change on disk is unanswered are held, not sent; a deleted file is
  no change; "when it creates the folder" is a folder missing or empty at start-up; no
  one-off reformat on the first save after VC1c, since only changed values are rewritten; the
  worker, not the app, computes a run's version, so every run carries it. Covered by store
  tests for each case, engine tests of saves and focus checks against changed files, the
  app's unit tests, a whole-app kittest test that pulls data sources behind the app's back,
  and the worker's and command line's tests of the version. Not tried by hand on Windows or
  Linux.
- **VC2 — A folder of queries (S–M):** built; planned in
  [Version control](version-control.md#vc2--a-folder-of-queries). Folders of `.sql` files you
  add (a repository's `queries/`) as a tree in the explorer, hidden and Git-ignored files left
  out, each file opened and saved in place through W6. The request other tools' users make most.
  - **VC2a — The folder list and the tree:** built; `[explorer] query_folders` in
    `settings.toml`, **File › Add query folder…**, the explorer's **Query folders** section
    with **Remove from list** and **Reload**, folders read by the engine with the `ignore`
    crate (hidden folders and what a repository's `.gitignore` files ignore left out), and
    read again when the window comes back to the front.
  - **VC2b — Opening and creating:** built; a file in the tree opens as **File › Open…**
    does, **New query here…** on a folder creates an empty `.sql` file (never over another)
    and opens it on the last focused console's data source, and a folder missing on this
    machine is listed dimmed. Whole-app kittest tests on a temporary clone with a
    `.gitignore`.
  - **VC2c — Manual and demo note:** built; a section,
    [Query folders](../book/src/explorer.md#query-folders), in The explorer, with links from
    the files chapters.

  **Exit:** a clone with `queries/sales.sql` and `queries/admin/users.sql` shows both and not
  `.git`; saving `sales.sql` shows in `git diff`; checking out a branch that adds a file shows
  it once the window is in front.

  **VC2 demo note:** built in #536, #537 and the manual's layer. In a terminal, `git init shop`,
  add `queries/sales.sql`, `queries/admin/users.sql` and `queries/scratch/try.sql` with
  `scratch/` in `.gitignore`, and commit. In DbRover, **File › Add query folder…** and pick
  `shop`: **Query folders** lists `shop`, open, with `queries` under it; inside are `admin`
  (holding `users.sql`) and `sales.sql`, and neither `.git` nor `scratch`. Hover `shop` for its
  path; `settings.toml` now has `[explorer] query_folders = ["~/…/shop"]`. Click `sales.sql`: it
  opens in a console (asking for a data source the first time if there are several); edit and
  ⌘S, and `git diff` in the terminal shows the edit. `git checkout -b refunds`, add
  `queries/refunds.sql`, and change `sales.sql`'s text with another editor; switch back to
  DbRover and `refunds.sql` is in the tree, and the console shows the new text. Right-click
  `admin` → **New query here…**, type `audit`, **Create**: `queries/admin/audit.sql` is created
  empty and opens on the data source of the console you were last in. Edit `settings.toml` to
  list a folder that doesn't exist: it shows dimmed, with "isn't on this machine" on hover.
  **Remove from list** takes `shop` off the list and leaves the clone as it was. Departures
  from the design: `.gitignore` files count only inside a repository, as for Git; the list is
  `[explorer] query_folders`; **New query here** opens on the console focused last, since
  right-clicking the explorer focuses the explorer. Covered by the store's listing tests, the
  engine's answer, the app's unit tests, and whole-app kittest tests on a temporary clone
  with a `.gitignore`. No screenshot of the section in the manual yet.
- **VC3 — Schema snapshots (S–M), with W13:** built; designed on 2026-11-05 in
  [Comparing schemas](schema-compare.md#snapshot-files-vc3), in W13's stack. A schema saved as
  a deterministic, diffable file (in the app and as `dbrover schema snapshot`), and W13
  comparing a live schema with one, so Git's history of the file is the schema's history. The
  format is TOML from DbRover's own writer, one column per line, with nothing volatile in it;
  `dbrover schema compare` exits as `diff` does, for CI.
  - **VC3a — Snapshot files:** built; the writer and reader, `dbrover schema snapshot`, and
    the engine's `SaveSchemaSnapshot`. A snapshot of a schema taken twice is the same file,
    tested on the PostgreSQL test server.
  - **VC3b — Comparing with a snapshot:** built; a snapshot as a side in the tab, **Save schema
    snapshot…**, and `dbrover schema compare`.

  **VC3 demo note:** built in #493 and #497, in W13's stack. Right-click `public` → **Save
  schema snapshot…** and save `public.schema.toml`; save it again and `git diff` shows nothing.
  Add a column and an index, then in a compare tab pick **Snapshot file…** on the left and
  `public` on the right: both are listed. On the command line, `dbrover schema snapshot shop
  public -o public.schema.toml` writes the same file, and `dbrover schema compare
  public.schema.toml shop:public` prints both differences and exits 1 (0 when the same, 2 on
  trouble). Departures from the design: a foreign key into another schema writes
  `references_schema` beside `references`, rather than `schema.name`, which a table named with
  a dot would make ambiguous; a `compare` side ending in `.toml` or naming a file is a file.
  Covered by golden and round-trip tests of the file, an engine test on the PostgreSQL test
  server (taken twice, identical; after a column and an index, both listed), a whole-app test
  saving from the explorer and comparing the file with a live schema, and tests of the binary.

  **Exit:** a snapshot of `public` on the PostgreSQL test server taken twice is identical; after
  adding a column and an index, comparing the live schema with the first snapshot lists both.

## Charts as code track

CH1, CH2 and CH3 built on 2026-11-06, CH4 on 2026-11-07, in #515 to #519, #522 to
#524, #526 to #531, and #533 and #534. **CH5, a fuller chart, is planned and not built:** the
kinds and keys those four left for later, and statistics, planned on 2026-11-16 in
[A fuller chart](charts-as-code.md#a-fuller-chart) after the manual's thin charts coverage
turned out to reflect a narrow feature set as much as a gap in the writing. It comes after RS7f
and RS7g and before RS8. What is still left for later is in
[Charts as code](charts-as-code.md#left-for-later). Proposed on 2026-11-04 in
[Charts as code](charts-as-code.md), after
asking for a simple syntax for charts of queries and reports. W12's chart, written down as a few
TOML keys (`kind`, `x`, `y`, `series`, `title`, `sort`, `limit`, …): in a comment block above a
statement, which opens its result on that chart and which the tab writes back, and as a report's
`[[chart]]`, written each run as an SVG or PNG file beside its other files. No charting library
is added. It came after CI fixes, the reports track and W13.

- **CH1 — A chart in a query's text (M):** built; started on 2026-11-06; planned in
  [Charts as code](charts-as-code.md#ch1--a-chart-in-a-querys-text-m), its decisions
  [confirmed](charts-as-code.md#ch1-confirmed). In layers, one PR each:
  - **CH1a — The plan:** the design and this entry, and the decisions confirmed against the
    code.
  - **CH1b — The spec:** its types in `dbrover-chart`, read from TOML with every problem as a
    sentence, resolved against a result's columns, `sort`, `limit` and the titles in the layout,
    and written back.
  - **CH1c — Finding the block:** the `-- [chart]` block above each statement, by the language's
    line comment.
  - **CH1d — The tab reads and writes it:** a statement with a block opens on **Chart**;
    problems in the editor and the tab; **Save to query** and **Copy for a report**.
  - **CH1e — Manual** and the demo note.

  **Exit:** a console whose statement has a block of bars by month opens as that chart; **Save
  to query** after switching to lines rewrites only `kind`, keeping the block's comments; a
  misspelt column shows the result's columns.

  **CH1 demo note:** built in #515 to #518 and the manual's layer, with a section, [A chart in
  the query](../book/src/charts.md#a-chart-in-the-query), in Charts. Make the shop
  from `examples/reports/shop.sql` in a SQLite data source, and run, in its console, net sales
  by month with a block above it: `-- [chart]`, `-- # Bars read best for three months.`,
  `-- kind = "bars"`, `-- x = "month"`, `-- y = "net"`. The result opens on **Chart** as three
  bars, September to November 2026, with no click on **Chart**. Click **Lines**: "Not in the
  query" and **Save to query** appear; **Save to query** turns `kind = "bars"` into
  `kind = "lines"` and touches no other line, the comment included, and ⌘Z puts the block back.
  `y = "nett"` shows "chart: `y = "nett"` isn't a column of this result: month, net" over the
  starting chart; `kind = "area"` is underlined in the editor, counted with the console's
  problems, and shown in the tab in place of the chart; a blank line between the block and its
  statement marks the block as belonging to none. `sort = "net desc"` and `limit = 2` chart the
  two best months, and the line under the chart says so. **Copy for a report** puts the chart
  on the clipboard as a `[[chart]]` with `file = "net by month.svg"`. Departures from the design:
  `y_title` stands above the plot where Y's name goes, since the layout writes no turned text;
  `series` and `stack` are refused as unknown keys until CH2; a statement sharing its line with
  another can't have a block written above it. Each is in
  [CH1 confirmed](charts-as-code.md#ch1-confirmed). Covered by `dbrover-chart`'s table tests of
  every problem, `dbrover-language`'s of finding and rewriting blocks, kittest tests of the tab,
  and a whole-app test of the exit on the shop.
- **CH2 — Series and stacked bars (S–M):** built; started on 2026-11-06, its details
  [confirmed](charts-as-code.md#ch2-confirmed). `series` splits one Y by a column's values, so
  `GROUP BY month, category` charts without a pivot, and `stack = true` stacks the bars.
  Horizontal bars and area wait until asked; histograms stay a `GROUP BY` in the query.
  - **CH2a — `series`.**
  - **CH2b — Stacked bars.**
  - **CH2c — The toolbar's Series and Stacked, and the manual.**

  **CH2 demo note:** built in #522, #523 and the toolbar's layer, with **Series** and **Stacked**
  in [The Chart tab](../book/src/charts.md#the-chart-tab) and the keys in
  [The keys](../book/src/charts.md#the-keys). On the SQLite shop of
  `examples/reports/shop.sql`, run `SELECT strftime('%Y-%m', l.ordered_on) AS month,
  p.category, SUM(l.amount) AS net FROM order_lines l JOIN products p ON p.id = l.product_id
  GROUP BY month, p.category ORDER BY month, p.category` and click **Chart**: the months are bars;
  pick **Series: category**, and each month has a bar per category, accessories, bikes,
  clothing and parts, in a colour each with a legend, and no pivot in the query. Tick
  **Stacked**: one bar per month, its categories piled up from zero, and hovering it shows each
  part and the total. **Save to query** writes `series = "category"` and `stack = true` into a
  new block above the statement, and **Export › SVG…** writes the same stacked bars, square
  where their pieces meet. A month without a category's row leaves a gap in it, counted under
  the chart; a ninth category would be named there as left out. `stack = true` over lines is
  refused with "`stack` stacks bars; this chart draws lines". Departures from the design: none
  of substance; the details settled are in [CH2 confirmed](charts-as-code.md#ch2-confirmed).
  Covered by `dbrover-chart`'s tests of reading a split, stacking and the spec's problems,
  kittest tests of the toolbar and of blocks with `series` and `stack`, an SVG test, and a
  whole-app test of the exit on the shop: stacked bars on screen and in the exported SVG.
- **CH3 — Charts from reports (M):** built; started on 2026-11-06, its decisions
  [confirmed](charts-as-code.md#ch3-confirmed). A report's `[[chart]]`, drawn from its result
  or its own DuckDB `query`, written through the staging folder with the other files. Past a
  kind's row limit a run fails rather than draw part of the data, unless the chart sets
  `limit`. `dbrover report run` prints and reports charts as outputs. The Reports
  [scope line](reporting.md#scope) moves one step: a chart stays one result's picture, in a
  console or as a report's file. In layers, one PR each:
  - **CH3a — The plan:** CH3's decisions confirmed, the Scope line's wording, and this entry.
  - **CH3b — Drawing without a window:** the SVG writer, the file palette and the line under a
    chart in `dbrover-chart`; the SVG helpers, the bundled fonts and a measure of their text
    (`ttf-parser`, already built for resvg) in `dbrover-picture`; the app's **Export ›**
    through them, unchanged on screen.
  - **CH3c — `[[chart]]` in the report file:** read and planned in `dbrover-report`, with
    `file` and its parameters, `.svg` or `.png`, `width`, `height` and `scale`, every problem
    naming the chart.
  - **CH3d — Running it:** a chart reads the result's pages beside the outputs, under its row
    and series limits, staged and put in place with the files; its warnings, metrics and
    `output_written` event; `dbrover report run` prints it and exits with 1 or 5.
  - **CH3e — A chart's own `query`:** run after the combine, in the locked workspace, under the
    combine's limits.
  - **CH3f — Manual,** the sales-by-category example with its chart and its October 2026 SVG
    checked in, and the demo note.

  **Exit:** `dbrover report run sales-by-category` writes Excel, CSV and an SVG equal byte for
  byte to a checked-in one; 251 bars without `limit` exit with 5 and leave no file; the
  report's tab lists the chart with the other files.

  **CH3 demo note:** built in #526 to #530 and the manual's layer, with a section,
  [Charts](../book/src/reports.md#charts), in Reports. Make the shop from
  `examples/reports/shop.sql` in a SQLite data source named `shop`, copy
  `examples/reports/sales-by-category.toml` into the reports folder and run it for October
  2026 (`2026-10-01` to `2026-11-01`). The tab names three files before the run, the Excel, the
  CSV and `sales-by-category-2026-10.svg` with a chart icon, under "1 source · 3 files", and lists
  all three once it finishes. The SVG is four bars, bikes, clothing, parts and accessories, the
  largest first, titled "Net sales by category", with "Charting 4 rows" under them, drawn from
  the chart's own `query` rather than the result's product and subtotal rows. `dbrover report
  run sales-by-category -p since=2026-10-01 -p until=2026-11-01` prints the three paths and
  writes an SVG equal byte for byte to `examples/reports/expected/sales-by-category-2026-10.svg`.
  A chart of 251 bars without `limit` fails with "Failed in chart 1 (bars.svg): it draws bars, at
  most 250 rows, and the result has 251", exits with 5 and leaves the output folder empty;
  `limit = 250` draws the first 250 and says so. `fiel = "x.svg"` is underlined in the editor as
  "chart 1: no key `fiel`; did you mean `file`?", and `query` in a report without `[combine]`
  says to add one. Departures from the design: the font file's advances leave out kerning, so a
  label of kerned capitals may sit up to 3% from where egui puts it; `query` was refused as an
  unknown key until CH3e. Each is in [CH3 confirmed](charts-as-code.md#ch3-confirmed). Covered
  by `dbrover-report`'s chart tests (reading, every problem, runs past each limit, no rows, a
  chart's own query), `dbrover-chart`'s and `dbrover-picture`'s tests of the writer, the measure
  and the number formatting, an app test of the tab, the engine's test of the example against
  its checked-in SVG on every platform, and `dbrover report run`'s exit tests.
- **CH4 — A chart for MCP clients (S):** built; started on 2026-11-07, its details
  [confirmed](charts-as-code.md#ch4-confirmed). A read-only `chart` tool that runs one query as
  `query` does, under its row limit, and returns a PNG (or SVG) of it. In layers, one PR each:
  - **CH4a — The `chart` tool:** its arguments, the spec read from JSON with a block's
    problems, the query run as `query` runs it, PNG and SVG replies, the audit log's entry.
  - **CH4b — Manual and demo note:** the MCP chapter's tool table; the track closed.

  **Exit:** over stdio, a `chart` call on the shop returns a PNG an MCP client shows; a data
  source the project doesn't serve to MCP clients refuses it; a result past the row limit is
  drawn cut, and the reply says so.

  **CH4 demo note:** built in #533 and this layer, with a row, `chart`, in
  [What the assistant can do](../book/src/mcp.md#what-the-assistant-can-do). Make the shop from
  `examples/reports/shop.sql` in a SQLite data source named `shop`, in a project allowed for MCP
  clients, and connect an assistant such as Claude Desktop (see
  [Connecting an AI assistant](../book/src/mcp.md)). Ask it to chart net sales by category: it
  calls `chart` with `SELECT p.category, SUM(l.amount) AS net FROM order_lines l JOIN products p
  ON p.id = l.product_id GROUP BY p.category ORDER BY net DESC` and `{"kind": "bars", "x":
  "category", "y": "net"}`, and shows four bars, bikes far above the rest, with "Charting 4
  rows" under them; the statement is in the shop's **History**, marked **MCP**. With the
  project's row limit lowered to 5, charting every product's price draws five bars, and both the
  picture and the reply say "only the first 5 rows were read, the project's row limit". A SQL
  Server data source without an MCP login isn't served, so `chart` on it answers that the
  project has no such data source. `"kind": "pie"` answers "chart.kind: `kind` is bars, hbars
  (horizontal bars), lines or scatter, not "pie"" — the sentence names whichever kinds there
  are, and CH5 adds to them. Departures from the design: none of substance; the details settled
  are in [CH4 confirmed](charts-as-code.md#ch4-confirmed). Covered by the MCP crate's unit tests
  of the spec, the drawing and both replies, and `crates/dbrover-mcp/tests/chart.rs`, the exit
  over stdio on the shop.
- **CH5 — A fuller chart (L):** built on 2026-11-17, after RS7g; planned on 2026-11-16 in
  [A fuller chart](charts-as-code.md#a-fuller-chart). The kinds and keys CH1 to CH4 left for
  later (horizontal bars as `kind = "hbars"`, stacked area as `kind = "area"`, a log scale
  through `y_scale`, per-series `colours` and a reference line), and statistics in two
  halves: **Summarise** writes the SQL for distributions and percentiles, so those see every row
  and travel as SQL, while the chart layer gains only what is honest over the points already
  drawn, a trend, a moving average and a mean or median line (`overlay`), each named in the line
  under the chart. A report refuses an overlay beside `limit`, since nobody reads an unattended
  file's caption; a console allows it. Facets stay out, with their cost written down, and the
  Reports [scope line](reporting.md#scope) does not move: one result, one picture. It comes
  after RS7f and RS7g, which were already in flight, and before RS8. In layers, one PR each:
  - **CH5a — Plan:** the design section, this entry, and the decisions confirmed against the
    code. Docs only.
  - **CH5b — Horizontal bars (S):** the value and category extents named with no mark changed,
    then `kind = "hbars"`: the left gutter capped at a third of the width with names shortened
    by measure, the value ticks at the wider spacing, a vertical zero line, stacking, and
    hovering by the slot along Y. `Ticks` is unchanged.
  - **CH5c — Stacked area (S–M):** `kind = "area"`, always stacked, as one `Mark::Band` a
    series: one `<polygon>` in the SVG, split into four-sided pieces by the app's painter, since
    egui fills only convex shapes; and `MAX_AREA_POINTS`.
  - **CH5d — A log scale (S):** decade ticks with 1-2-5 inside while the axis spans few of
    them; zero and negative values as counted gaps; `y_zero`, bars, hbars and area refused.
  - **CH5e — Colour control (S):** `colours` by position, hex only, overriding the screen's and
    the file's palettes at the same index so a file still matches the screen; a contrast hint in
    the tab rather than a colour the app changes.
  - **The kinds become one picker (S):** unplanned, between CH5e and CH5f. The chart toolbar's
    row held one item more than it had; five kinds with **Summarise** beside them wrapped it,
    and the second row took a small chart's plot under the floor below which nothing is drawn.
  - **CH5f — Summarise writes SQL (M):** a menu on a column of numbers writing a distribution
    or percentiles as a new statement **below** the original, with its own `[chart]` block, the
    original untouched and one undo step; its range read in SQL, never from the rows fetched;
    per-dialect templates, and the item disabled where an engine has no percentile function.
    A console affordance only.
  - **CH5g — The overlays (M):** `overlay` and its phrases, one per series, dashed through a
    stroke on the line marks; the note naming each overlay and its basis; refusals on an area
    and on stacked bars, and `overlay` with `limit` refused in a report.
  - **CH5h — Manual and demo note (S):** the new kinds, keys and **Summarise** written into the
    manual's charts page, extending it rather than repeating it.

  Demonstrated on the SQLite shop of `examples/reports/shop.sql` and the manual's own gallery
  database. The five best customers draw as horizontal bars with their names in full down the
  left side, where the same chart standing up cuts "Rain jacket (clothing)" to twenty
  characters. Category shares by month draw as four piled bands whose blue one visibly breaks
  where March has no Swiss order, and the exported SVG writes one `<polygon>` a band. Every
  product's net sales against its price on a log scale draws seven of eight points with
  "1 gap in net: zero or negative on a log scale" under it, the axis labelled by powers of ten.
  `colours = ["#e34948"]` puts that exact red in the exported file while the second series keeps
  the palette's own `#eb6834`. **Summarise › Distribution into 10 buckets** on a price column
  writes a bucketing statement at line 3, below an untouched original, which ⌘Z takes back whole
  and which runs and opens as bars of `bucket` against `row_count`. `overlay = ["trend",
  "mean"]` draws two dashed lines in the series' colour over its solid one, under
  "Charting 55 rows · Trend and mean over those 55 rows, by day"; the same spec with `limit` in
  a report is a problem in the file, which `dbrover report run` exits 3 on before anything
  starts. Departures from the design: six, each written down in
  [CH5 confirmed](charts-as-code.md#ch5-confirmed) — decade ticks taking how many labels fit
  rather than a decade count, the cross-platform guard being a `const` rather than a second
  example chart, `colours` taking a single colour as a list of one, **Copy the SQL** being a
  toggle rather than a menu item, a moving average longer than the chart being a sentence in
  the note rather than a key problem, and the toolbar's five kind buttons becoming one picker
  when the row they were a part of ran out of width. Covered by the chart crate's own tests, the SQL crate's
  per-dialect snapshots, the report crate's file problems and limits, and six kittests on the
  shop, one per layer's exit.

  **Exit:** on the SQLite shop, a top-twenty of customers draws as horizontal bars with
  readable names; category shares by month draw as a stacked area that matches its SVG; a
  scatter of prices on a log scale reads at every size; `colours = ["#e34948"]` holds on both
  themes and in the file; **Summarise › Distribution** writes bucketing SQL below the statement,
  which charts as bars; `overlay = ["trend", "mean"]` draws both with the note naming their
  basis, and the same spec with `limit` in a report exits 3.

## Design and documentation track

Runs alongside the feature milestones rather than after them: each item is usable on its own.
They build on each other in this order, because each one reuses what the one before it made:

```mermaid
flowchart LR
    D1[D1 Logo and palette] --> D2[D2 Vibrant UI]
    D1 --> D4[D4 Website]
    D2 --> D3[D3 User manual]
    D3 --> D4
    D2 --> D5[D5 Native look on macOS]
    D4 --> D6[D6 Front page refresh]
    D2 --> D7[D7 Roomier buttons and menus]
    D7 --> D8[D8 Dialogs and tabs]
    D8 --> D9[D9 Data sources into projects]
    D3 --> D10[D10 Cookbook]
```

### D1 — Logo and brand palette

- A logo mark that works from 16 px (tab icon, favicon) up to a hero image: a simple, bold
  shape, readable in one colour, drawn as SVG.
- A small palette derived from it: one primary accent, one secondary accent, and the success,
  warning and error colours, each with light- and dark-theme variants. D2 builds the UI theme
  from these values, so the logo and the app clearly belong together.
- Exports: `assets/brand/logo.svg` (full colour), `logo-mono.svg` (one colour), a PNG set for
  the window icon (eframe's `ViewportBuilder::with_icon`) and the macOS `.icns`.
- Process: three or four concepts side by side, pick one, refine it.

**Exit:** the DbRover window, the README and the repository's social preview show the logo.

**Demo note:** built in #7. The mark is "Strata", a database cylinder cut into a lid and two
slabs, picked from four concepts; [brand.md](brand.md) has its construction, the files and the
palette with its contrast ratios. `assets/brand/export.sh` regenerates every PNG and the
`.icns` reproducibly. The window and the README show the logo. The social preview is a
repository setting rather than a file: `assets/brand/social-preview.png` is uploaded under
**Settings → General → Social preview**, and has to be uploaded again whenever it changes.

### D2 — A more colourful, vibrant UI

egui's default look is deliberately neutral grey. This replaces it with a theme of DbRover's own:

- **Theme module.** `Visuals` built from the D1 palette for light and dark mode: accent-tinted
  selection, hover and active states, panel and tab-bar colours, and an `egui_dock` style to
  match. The theme follows the system setting, with an override in the View menu.
- **Colour that carries meaning:**
  - A colour per data source, shown on its explorer row, its console tabs and a band along the
    top of the console (the colour planned in M1's follow-ups; it lands here).
  - Coloured icons per catalog node kind.
  - Status dots and run status in the palette's success, warning and error colours.
- **Icons.** An icon font (Phosphor, via `egui-phosphor`) for toolbar buttons, tree nodes and
  menus, instead of text-only buttons.
- **Typography.** Inter for the UI and JetBrains Mono for SQL and results, bundled (both
  under the SIL Open Font License).
- **Syntax and grid colours** retuned to the palette; a zebra-striped grid with a tinted
  header.
- **Contrast:** text stays at WCAG AA contrast against its background in both themes, checked
  by a unit test over the palette.

**Exit:** before/after screenshots of each panel in both themes are in the PR, and the app
still reads well in both.

**Demo note:** built in #10, with before/after screenshots of each panel in both themes.
Decisions, including why icons have a font family of their own, are in
[look-and-feel.md](features/look-and-feel.md).

### D3 — User manual

- **mdBook** in `book/`, written for someone who has never seen DbRover. Chapters:
  1. Install and first launch
  2. Data sources: adding, testing, passwords and the keychain
  3. Explorer: browsing, filtering, definitions
  4. Query consoles: running, results, cancelling, errors
  5. Keyboard shortcuts
  6. Where DbRover keeps its files
  7. Troubleshooting (TLS, keychain prompts, logs)
- **Screenshots generated, not hand-taken.** egui_kittest's snapshot feature renders the
  app headlessly (wgpu), against a fixture database. Running one test regenerates every image,
  so they never go stale.
- **Kept in step with the code.** Each milestone's PR updates the chapters it affects, and CI
  builds the book (`mdbook build`, plus a link check) so a broken page fails the PR.

**Exit:** the manual covers everything up to the current milestone, and builds in CI.

**Demo note:** built in #11, covering everything up to M5: data sources and the keychain,
the explorer, consoles (saved consoles, transactions, history, completion, sorting, filtering,
export and grid editing), the keymap, files and troubleshooting. All eleven images are rendered
by one ignored test (`screenshots::regenerate_screenshots`), and CI builds the book with
`mdbook-linkcheck2`.

### D4 — Website on GitHub Pages

- A landing page with the logo, a one-paragraph pitch, screenshots from D3, and links to the
  manual, the source and (later) downloads. Plain HTML/CSS in `site/`, styled with the D1
  palette. No framework needed for one page.
- The manual (D3) is published under `/manual/` on the same site.
- **Deployment:** a GitHub Actions workflow builds the landing page and the book on every push
  to `main` and publishes them with `actions/deploy-pages`. PRs only build, so a broken site
  fails the PR without going live.
- **Hosting:** GitHub Pages from this repository, which is public, so the free plan covers it.
  (While it was private, Pages would have needed a paid plan or a separate public repository.)

**Exit:** the site is live, linked from the README, and redeploys on every merge to `main`.

**Demo note:** built. <https://dbrover.org> (first published at `navasvarela.github.io/dbdesk`,
then dbdesk.org) is one hand-written page in `site/` (HTML and CSS, the app's palette and bundled fonts, dark first
with a light theme), with the manual under `/manual/`. `site/build.sh` assembles both, copying the logo, fonts and database
logos from `assets/` rather than keeping second copies. `.github/workflows/pages.yml` builds it
on pull requests that touch it (checking the landing page's links with lychee, offline, and the
manual's with mdbook-linkcheck2) and publishes it on every push to `main`. The Welcome tab's
**Open the manual** now opens the published manual. The Download button goes to the releases
page, which is empty until the first release is published.

### D5 — A native look on macOS

DbRover keeps egui for everything inside the window, but on macOS its chrome becomes the
system's. The design, decisions and risks are in [A native look on macOS](macos-look.md). In
layers, one PR each:

- **D5a — One list of commands:** the egui menu bar is built from a list of app commands (id,
  label, keymap shortcut, enabled and checked state), and every menu click and file shortcut
  runs through one function. No visible change.
- **D5b — The macOS menu bar:** a native menu bar built from the same list with `muda`: the app
  menu (About, Check for updates…, Settings… ⌘,, Services, Hide, Quit), File, Edit (routed to
  the focused egui widget), View, Code, Window and Help, kept in sync with enabled and checked
  state and the keymap. The egui menu bar stays on Windows and Linux.
- **D5c — An integrated title bar:** the content runs under a transparent title bar, with room
  for the window buttons; the top strip drags the window and double-click zooms.
- **D5d — The system font and accent colour:** SF Pro and SF Mono read from the system at
  runtime (never bundled), falling back to Inter and JetBrains Mono, and the system accent
  colour for selection and focus, following changes.
- **D5e — The manual:** the menu bar and the macOS look in the book.

**Exit:** on a Mac, DbRover's menus are in the menu bar, ⌘, opens Settings, ⌘Q still asks before
rolling back an open transaction, the window has no separate title bar, and text is in the
system font with the user's accent colour; Windows and Linux look and behave as before.

**Demo note:** done; the native parts were tried by eye on a Mac with the released app on
2026-11-03 (see [As built](macos-look.md#as-built)). What to try: on a Mac, the menu bar at the top of the screen has **DbRover** (About,
Check for updates…, Settings… ⌘,, Services, Hide, Quit ⌘Q), File, Edit, View, Code, Window and
Help (**DbRover manual**); there is no egui menu in the window. Open a console, type, and
**Edit → Undo** should undo in the editor; select cells and **Edit → Copy** copies them as TSV. In
manual commit mode, run an `INSERT` and press ⌘Q: DbRover should ask before rolling back. **File → Save**
is greyed out until a console's tab is selected, and rebinding `file.save` in `keymap.toml`
changes the menu's key after **Reload**. The window has no title bar of its own: the traffic
lights sit on DbRover's top strip, which moves the window when dragged and zooms it when
double-clicked. Text is SF Pro and SF Mono, and selections are tinted with the system accent
colour; switch the accent in System Settings and DbRover follows when you return. On Linux and
Windows nothing changes but **Settings…** showing its new key, Ctrl+Comma. Covered by tests of the command list
and both menu layouts, kittest tests of the egui menu (every item, shortcut, enabled state and
tooltip, and that items run their commands) and of the title strip (title, room for the window
buttons, none in full screen), tests of Edit commands' input events and of shortcut-to-key-
equivalent conversion, font loading and its fallback, and accent selections against WCAG AA for
each of macOS's accents.

### D6 — A front page that shows what DbRover does

D4's page was written before the first release and last changed with ClickHouse (#61). It tells
visitors to build from source although releases are out and update themselves, misses most of
what shipped since 0.6 (SSH and TLS, safety levels, the schema helpers and Modify table, the
grid's database-side sort and filter, export of every row and CSV import, the history, `.sql`
files and parameters, find and replace, MCP, projects, the macOS look, and H1's files), and
shows one static screenshot under six equal cards. In layers, one PR each:

- **D6a — Plan:** this section.
- **D6b — Content:** every stale statement corrected and the copy rewritten on the current
  layout; the page states facts only, each one backed by the manual.
- **D6c — Pictures and clips:** the screenshot machinery records frames while a scene
  scripts typing and clicks, and renders the tour's pictures in both themes; `site/clips.sh`
  encodes them with ffmpeg into WebM (VP9) and MP4 (H.264) with a poster, and the stills into
  WebP. The hero clip opens a data source, expands the tree, types a query with completion,
  runs it and filters the results in the database. This lands before the layout, so the
  layout's first commit already has its pictures and no placeholder images enter the history.
- **D6d — Layout:** a hero with a short, specific headline and a download button that names
  the visitor's platform and the version; a strip of three differentiators; a feature tour in
  alternating rows, each with its own picture (writing SQL, the results grid, changing the
  schema, staying safe, AI assistants through MCP, connecting anywhere, making it yours); and a
  download section for every platform, with the checksums and the updater. Works at phone
  width, in both themes, in the D1 palette and fonts.
- **D6e — Docs:** regenerating the clips in [testing.md](testing.md), the README, and the demo
  note.

Decisions:

- **The version is written in at build time.** `site/build.sh` writes the version, and the
  release file names, into the page. No GitHub API call at runtime: the page stays static and
  works with scripts off, and can't be rate-limited. The Pages workflow passes the latest
  published release; a local build uses the workspace version from `Cargo.toml`.
- **Platform detection is a progressive enhancement.** Without scripts, the hero links to the
  download section; with them, a few lines pick macOS or Linux from the user agent. Windows
  visitors get the download section, which says Windows builds aren't published yet.
- **Pictures for the page are rendered, never taken by hand,** like the manual's: a sibling of
  the screenshot test renders the tour's scenes in both themes at a smaller window, so the UI
  reads at the size the page shows it, and records the clips. They are encoded once, by hand,
  into `site/media/` (WebP stills, WebM and MP4 clips, PNG posters) and committed, replaced in
  place, never versioned by name. Nothing new runs in CI.
- **Light and dark pictures are chosen with `<picture>` and `prefers-color-scheme`;** clips
  pick a source the same way with `<source media>`. Under `prefers-reduced-motion` the poster
  is shown instead of the clip.
- **Unreleased features are labelled.** The tour describes what is on `main`, and marks what
  the current release doesn't have yet (Modify table and H1's files when this lands), so a
  visitor who downloads it isn't promised more than they get. The label comes off with the next
  release.
- **The "making it yours" row shows the files themselves** as text, which says more about
  `actions.toml`, `snippets.toml` and `theme.toml` than a picture of a menu.

Risks:

- **Weight in git.** Every clip lives in the repository forever, and every regeneration adds
  its bytes again. Budget: the hero clip at most about 2 MB per format, stills under 200 KB
  each; regenerate only when the UI visibly changes.
- **Clips go stale** like any picture; regenerating is one test and one script, documented in
  testing.md.
- **Claims drift from the app.** The copy links each section into the manual, which is kept in
  step with the code, so a stale claim has one obvious place to be checked against.
- **Numbers on the page** (download size) are measured from the release's files and say so;
  they are updated by hand when a release changes them noticeably.
- **A version bump went live before its release.** Merging the bump to `main` redeployed the
  page with the new version's download links, which 404ed until the tag's release was
  published. Now the Pages workflow takes the latest published release instead, and publishing
  a release redeploys the page.

**Exit:** dbrover.org says how to download the current release for each platform, shows every
major feature with a picture or clip in both themes, and reads well on a phone.

**Demo note:** built. <https://dbrover.org> opens on "Seven databases, one native app" and a
13-second clip of DbRover opening a SQLite data source, completing `SELECT * FROM orders`,
running it and having the database filter and sort the rows, in the visitor's theme. The
download button names the platform and version (**Download for macOS · v0.11.0**), with the
AppImage and `.deb` beside it; three differentiators follow, then seven rows: writing SQL, the
grid, changing the schema, staying safe, MCP, connecting, and the files that make it yours, each
with a picture cropped to what it shows (the last shows the files themselves), in light or dark
to match the page. The download section covers macOS, Linux and Windows, the checksums and the
updater. Modify table and H1's files carried a **Next release** label until v0.12.0 shipped
them. The pictures and clip are rendered by `screenshots::site::record_site_media` and encoded
by `site/clips.sh` (see [testing.md](testing.md#website-pictures-and-clips)): 2.6 MB in all,
the clip about 0.3 MB as MP4 and 0.4 MB as WebM per theme, each still under 60 KB. Download
sizes on the page were read from the v0.11.0 release's assets (`gh release view v0.11.0 --json
assets`): the AppImage is 38,885,880 bytes, the `.dmg` 78,262,644. No startup time or memory
figure is claimed, because none was measured.

### D7 — Roomier buttons and menus

D2 gave the controls DbRover's colours but kept egui's proportions, and the result reads as
"too crowded and unloved" (2026-11-01): menu entries with two points of padding, buttons with
no outline on a panel of nearly their colour, dialogs with a menu's margin, and one kind of
button for every action. The design is in [Buttons and menus](buttons-and-menus.md). In layers,
one PR each:

- **D7a — Plan:** this section and the design page, with before and after pictures of a few
  screens in both themes.
- **D7b — Spacing and sizing tokens:** control height, button padding, item spacing and the
  window margin as named values in `theme.rs`.
- **D7c — Buttons:** secondary buttons and fields outlined at rest, a primary and a danger
  button that answer the pointer, square icon buttons, and each dialog's main and destructive
  actions using them.
- **D7d — Menus:** DbRover's menu style for every menu, context menu and the menu bar, through
  `widgets` helpers rather than egui's own.
- **D7e — Dialogs:** dialogs framed with the window margin, and the manual's and website's
  pictures rendered again.

**Exit:** menus, buttons and dialogs have room around their text in both themes, a destructive
action can't be mistaken for Cancel, the explorer and grid stay dense, and the macOS menu bar is
untouched.

**Demo note:** built. What to try: right-click a table in the explorer or a cell in the grid,
and the menu's entries are padded and as tall as a button, with a highlight that follows the
pointer without gaps; on Linux and Windows the menu bar's titles highlight like buttons. Buttons
and fields have an outline at rest. **Delete…** on a data source asks in a dialog with room
around its text, and **Delete** is red beside an outlined **Cancel**; the data source dialog's
**Save** is filled with the primary colour and darkens under the pointer. Running `DELETE FROM`
a table without `WHERE` asks with a red **Run anyway**. The results grid keeps its row height.
The manual's pictures and the website's stills and hero clip show the new look.

### D8 — One style for dialogs, and tabs for what stays open

D7 gave dialogs room and buttons by role, but each of the 31 popups still lays itself out: a
title in one of three styles, a row of buttons built by hand, a width of its own, and some
roles missing (the object dialog's **Execute** is plain even for a `DROP`). A few of them are
popups only because the dock once held nothing but consoles: the history and an object's
definition float over the console they belong beside. The design is in
[Dialogs and tabs](dialogs-and-tabs.md). In layers, one PR each:

- **D8a — Plan:** this section and the design page. Its four open questions were answered on
  2026-11-03: the cell viewer becomes a side panel, export and CSV import runs move to the status
  bar, and the object dialog and program output stay windows.
- **D8b — The dialog kit:** four dialog sizes as a parameter of `widgets::dialog`, the form
  header and footer in every modal, one primary or danger action in each, and the floating
  windows that stay with the same footer, opening at the right of the app's window.
- **D8c — Cards for the data source and object dialogs,** so their fields have an outline and a
  card in both themes.
- **D8d — History as a tab,** one per data source, restored after a restart.
- **D8e — Definitions as tabs,** with **Open in console**; not restored, since loading one needs
  a connection.
- **D8f — The config files' problems in Settings:** `snippets.toml` on the Editor page and
  `theme.toml` on the Appearance page, like the keymap, custom actions and exports already are.
- **D8g — The cell viewer as a side panel** in the console, following the selected cell.
- **D8h — Export and CSV import run in the background,** with their progress and Cancel in the
  status bar.
- **D8i — Manual,** pictures and text.

**Exit:** every modal has the same header, footer and sizes, every destructive action is red,
the history and definitions are dock tabs, the cell viewer is a panel, no export blocks the app,
and no config file's problems open a window.

**Demo note:** built; the design page's demo note says what to try.

### D9 — Data sources into projects in one step

P0 groups data sources into projects, but only from the data source's side: a new one is created
from the toolbar's `+`, lands in **No project**, and is moved afterwards, and an existing one is
moved by opening its menu and picking a project by name — while the project header it belongs
under is a few points away on screen. Both are two steps for something the user was already
pointing at. D9 adds the two gestures that start from the project instead, and changes nothing
underneath: `projects.toml`, the `project` id on each data source and `MoveToProject` stay as P0
left them. The design is in [Data sources into projects](explorer-projects.md). In layers, one
PR each:

- **D9a — Plan:** this section and the design page.
- **D9b — New data source in a project:** a **New data source ›** submenu at the top of a project
  header's menu, and of **No project**'s, opening the dialog with the project already set; the
  `New` and `NewService` actions carry an `Option<ProjectId>`, so the Welcome tab's copy of the
  same menu has to say it creates in none.
- **D9c — Drag a data source onto a header,** including onto **No project** to take it out of a
  project: the accent highlight on a valid target, silence over its own group and over anything
  that isn't a project, and auto-scroll in the panel's top and bottom edge bands. Writes
  DbRover's first kittest drag test.
- **D9d — Manual,** pictures and text.

**Exit:** a data source can be created into a project from that project's own menu, and moved
between projects, and out of one, by dragging its row onto a header; the toolbar's `+`, the
Welcome tab and **Move to project ›** keep working as they did.

**Demo note:** built; the design page's demo note says what to try.

### D10 — A cookbook of worked examples

The manual is a reference, one chapter per feature, and only [Reports](../book/src/reports.md)
walks a reader from an empty file to a result. D10 adds a **Cookbook** part: task-led recipes
that start from a goal (a monthly report to Excel, a slow query made fast, a teammate given the
data sources without the passwords, a blocking session found and stopped) and end with what the
reader should see, linking to the reference chapters for the detail. They run on one sample
dataset, the bike shop of `examples/reports/shop.sql`, loaded into SQLite, PostgreSQL, MongoDB
and MinIO by `just shop`. What a recipe asks the reader to copy lives in `examples/cookbook/`,
included into the page by mdBook and run by the example reports' existing engine test; no CI job
or service is added. Cloud recipes say what they were tried on and what wasn't tried against the
real service. The design is in [A cookbook of worked examples](cookbook.md), its questions
answered on 2026-11-28 as proposed. In layers, one PR each:

- **D10a — Plan:** this section and the design page.
- **D10b — The sample shop:** the PostgreSQL shop, the archive's Parquet in MinIO, the settings
  template, `just shop`, and the checks that the two shops agree, that the files parse and that
  every include resolves; the part's first two pages.
- **D10c — Configuration:** an SSH tunnel, a password manager, a careful production data
  source, sharing data sources.
- **D10d — Querying:** a question to a chart, a query with parameters, a slow query from its
  plan, finding a value.
- **D10e — Reports:** a monthly report on a schedule, sales half archived in S3, testing a
  report in CI.
- **D10f — Cloud:** RDS and Aurora with IAM, Parquet in S3, BigQuery's and Snowflake's and
  Databricks' cost guards.
- **D10g — Operations and demo note:** a nightly dump restored into a scratch database, a
  blocking session stopped.

**Exit:** on a clean checkout, `just shop` loads the shop and writes a settings folder that
DbRover opens with every data source connecting; `mdbook build` passes with the Cookbook part;
the checks pass on CI's Linux runner; every recipe is dated as walked through on that data, or
says what wasn't tried against the real service.

**Demo note:** built on 2026-11-28 in #738 and the six layers stacked on it, the seventeen
recipes as planned. Load the shop with `just shop`, open DbRover on it with
`just run --config-dir "$PWD/target/cookbook/settings"`, and follow any recipe from **The
cookbook**. The departures, and what walking the recipes through found:

- **How the recipes were walked through.** Screen control wasn't available, so each recipe was
  clicked through headlessly instead: the whole app driven by egui_kittest against the compose
  servers, step by step as its page says, from a scratch test module that isn't committed. The
  reports, dump and CI recipes were run from the command line, the crontab lines in an empty
  environment as cron runs them. Each recipe's last line says what was tried, and what wasn't.
- **What the walk-throughs corrected in the drafts:** **Test connection** doesn't offer to trust
  an unknown SSH server, it fails with the fingerprint, and the question comes when the saved
  data source first connects; the import dialog ends with **Close**; after the slow query's
  index PostgreSQL uses a bitmap index scan and still sorts; Search data reads four tables and
  stops counting at *100+*; History writes a statement's values on one comment line; a schema
  is dumped from its own menu, and **Save…** saves a dump without running it.
- **No pictures of the cookbook's own:** the recipes link to the chapters' pictures, which
  question 9 allowed.
- **`just shop`** copies only the example reports that run on the shop, so **Reports** lists no
  report that can't run.
- **Seen in passing, not fixed here:** the archive report says it read *0 bytes from its bucket
  in 0 requests* from MinIO although it read the archive; under cron's `PATH`, DbRover doesn't
  find Homebrew's `pg_dump` 18 for a PostgreSQL 17 server and suggests `postgresql@17`; and the
  cookbook's tests leave their `dbrover_cookbook_*` databases on the compose PostgreSQL, where
  the explorer lists them, until the next run drops them.
