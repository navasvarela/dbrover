# Documentation review, December 2026

Status: **review done on 2026-12-04**; the fixes are in the stack of pull requests that starts
with this file. What is left is under [Follow-ups](#follow-ups).

Every page of the manual (`book/src`: 42 chapters and the cookbook's 24 pages, about 100,000 words) and the
contributor docs (`README.md`, `CONTRIBUTING.md`, `docs/architecture.md`, `docs/testing.md`,
`docs/adding-a-database.md`, `docs/releasing.md`) was read and compared with the code in
`crates/`. Numbers the pages quote were checked on the sample shop, loaded into SQLite and a
PostgreSQL 17 container; schema compare's output was checked with DbRover 0.44's
`dbrover schema` commands.

## Who the review read for

1. **Someone who has never used a database client.** They don't know what a data source, a
   schema or a transaction is, and need to be told what to click and what they will see.
2. **Someone who knows SQL but not DbRover.** They know the databases; they need DbRover's own
   ideas (data sources, projects, consoles, files, parameters, safety levels, reports) and
   where each feature is.

## What is good

The manual is thorough and accurate as a reference: one chapter per feature, every setting
listed, edges described, and a consistent, plain, feature-led voice. The cookbook's recipes are
strong: each has the same sections, real numbers to check against, and text included from
`examples/cookbook/`, which `crates/dbrover-engine/tests/report_examples.rs` runs. Most factual
claims checked out against the code.

## The gaps, by how many readers hit them

Ranked by reach: a gap on a page every reader opens comes before one on a page few open.

### 1. Getting started stops at installing (every new reader)

**Getting started** had one page, *Install and first launch*, which ends at an empty explorer.
Nothing took a reader from there to a first data source, a first query and a first result. The
nearest walk-through, *Your first report*, assumes the reader can add a data source and run a
script already.

**Fixed:** *Your first query* (`book/src/first-query.md`): a SQLite data source made with
**New…**, `shop.sql` run, the explorer browsed, a table's rows opened, a question answered with
SQL, charted and exported, with the numbers the reader should see. It needs no server, no
password and no clone. The introduction gained *Where to start*, and the install page links the
walk-through.

### 2. DbRover's own ideas are never explained together (every new reader)

Data sources, projects, consoles, files, query folders, parameters, safety levels, reports,
the history and the settings folder were each defined, if at all, inside their own chapter, and
used everywhere else without a link. Nothing said how they fit together.

**Fixed:** *How DbRover fits together* (`book/src/concepts.md`), a page of one section per idea:
what it is, why it is there, and the chapter with the details.

### 3. Database words are assumed (readers new to databases)

Schema, primary and foreign key, index, view, transaction, commit and rollback, session, lock,
DDL, role and grant, TLS, SSH tunnel, keychain, IAM, warehouse and Parquet are used without a
definition on every page. *DDL* is on every table's menu and defined nowhere.

**Fixed:** *Words this manual uses* (`book/src/glossary.md`), in Reference, linked from the
introduction, the concepts page, data sources, the explorer, tables, views and schemas, and
users and roles.

### 4. Feature pages have no example a reader can repeat (readers of every feature chapter)

The cookbook's sample shop loads with one command, yet the feature chapters' examples run on
other data: the screenshot fixture in `crates/dbrover-app/src/screenshots.rs` (`orders`,
`order_items`, `placed_at`, `main."Order Items"`), or made-up names (`analytics`, `public`,
`shop-dev`). A reader who tries them gets errors. Pages with no example at all: data sources,
the explorer, tables, views and schemas, users and roles, ER diagrams, table data, files and
parameters, query plans, the history, exporting and the MCP chapter.

**Fixed:** a *Try it on the shop* section on each of those pages, and on charts, dump and
restore, data search and server activity, with numbers checked on the shop; consoles.md gained
*A first query* near the top, where the run keys first appeared at line 211, after the editor's
whole reference. The data source chapter gained *An example: the shop on PostgreSQL*.

**Left:** the chapters' own inline examples and their screenshots still use the fixture. Moving
both to the shop needs the screenshots recorded again (see follow-ups).

### 5. Troubleshooting misses the most common failures (most readers, once)

`troubleshooting.md` covered TLS, the keychain, timeouts, SSH, a SQLite path and a few files.
It had nothing for: a refused connection, a wrong password, a missing database, a `${NAME}`
placeholder that isn't set, a lost connection, *relation does not exist* (which every reader of
the PostgreSQL shop meets, since its tables are in the schema `shop`), a query that never ends,
an aborted transaction, expired cloud sign-in, a missing `pg_dump`, a failing report, an AI
client that doesn't see DbRover, and an unsigned first launch.

**Fixed:** sections *Connecting*, *A query fails*, *Cloud sign-in*, *Dumps*, *A report fails*,
*An AI assistant doesn't see DbRover* and *DbRover won't open the first time*, each grounded in
the code's own messages (`dbrover-core/src/error.rs`, `dbrover-core/src/placeholder.rs`,
`dbrover-dump/src/choice.rs`, `dbrover-cloud`, `dbrover-engine/src/report_source.rs`,
`dbrover-mcp/src/project.rs`). The keychain entry's message was corrected (below).

### 6. Reports: no "why", and basics after tuning (readers of reports, the longest page)

`reports.md` is 16,000 words. Its opening packs sources, DuckDB, lookups, profiling and disk
spill into four sentences and never says when a report beats a console. *Your first report*
runs an example but skips how to download the files and that `until` is excluded. The first
report a reader can study comes after 2,100 words on runs and hints, and the command line,
the reason most people want a report, starts 87% of the way down. The first reference example
queried tables the shop doesn't have.

**Fixed:** *When to use a report*, which defines source, combine, output, chart and run before
they are used; the first report's steps now link the first-query walk-through, say how to
download from GitHub and that `until` is excluded; the first reference example runs on the
shop, with what it writes.

**Left:** reordering the page (intro → first report → write your own → file reference → tab →
command line → troubleshooting → several sources → runs and performance → scale), or splitting
it. Inbound `reports.md#…` links from 13 files would break silently on a split, since the link
check doesn't check anchors; see follow-ups.

### 7. Recipes are not linked from the chapters they illustrate (readers of feature chapters)

None of the data source pages, nor server activity, data search, dump and restore, objects,
parameters, charts or query plans, linked the cookbook recipe that is their worked example.

**Fixed:** each links its recipe.

### 8. Common tasks with no recipe (readers who start from a goal)

Ranked by reach, the cookbook audit found these missing: connect to a first database; change
rows in the grid; send rows to CSV or Excel; draw the tables as a diagram; query MongoDB; let an
assistant read, and only read; make a read-only login; back up a SQLite file.

**Fixed:** *Load a spreadsheet into a table*, *Fix a few rows by hand, and undo it* and *Check a
migration before it reaches production* are new recipes, in a new *Working with data* group and
in *Operations*. Connecting, exporting, diagrams, a read-only login and a read-only assistant are
now covered by the walk-through and the *Try it on the shop* sections.

**Left:** a MongoDB recipe, and a SQLite backup recipe.

### 9. Smaller gaps, page by page

- **data-sources.md:** the field tables don't follow the dialog's order (Sign in with,
  Password and Password from a command come before TLS and SSH in the dialog); Trino's fields
  are on another page with no link; TLS moving Trino's port from 8080 to 443 isn't said.
- **Cloud service pages:** none says what its preset fills in, or the first failure on each
  cloud (Cloud SQL's authorised networks, Azure SQL's firewall, an RDS user without `rds_iam`).
- **object-storage.md:** examples use made-up buckets instead of the shop's `lake`; **Refuse a
  lake above** and Azure's **Signed in with** aren't in its field table.
- **sharing.md:** the list of paths that travel with an export misses the Snowflake key file and
  a bucket's credentials file; *Could not import* errors aren't explained.
- **Twelve cloud pages end in "Not tried against … yet" checklists**, which read like a
  maintainer's to-do list to a first-time reader.
- **explorer.md:** the context-menu table misses **Search data…**, **Dump…** and **Restore into
  this database…**; nothing covers a first expand that fails, or a table that isn't shown.
- **users-roles.md:** never shows how to let a PostgreSQL role read a schema (`GRANT` in a
  console, or `pg_read_all_data`), since the dialog has no privileges section.
- **dump-restore.md:** no troubleshooting for *permission denied* from `pg_dump`, `CREATEDB` to
  restore into a new database, or a dump's locks; MySQL's `--single-transaction` isn't said.
- **charts.md:** its gallery runs on the screenshot fixture, not the shop.
- **settings.md:** lists pages without saying why you would change them, and misses **Ask the
  database to prepare statements**, the theme and snippet sections and the *Reload / Keep mine*
  banner.
- **shortcuts.md:** doesn't say which keys work in a report's editor (⌘S, ⌥⌘L, ⌘↵, F8, find).
- **files.md:** misses `dumps.toml`, and in the data folder `dump_schedules.toml`, `dump-runs/`
  and `map-tiles/`; its `projects.toml` example lacks `reports` and `activity`.
- **mcp.md:** step 3 doesn't say the copied block must be merged into an existing
  `mcpServers`; "MCP login" is used before it is defined.
- **customising.md:** examples don't run on the shop and never say why you would write an
  action, a snippet or a theme.
- **Menus are written two ways,** `File → Open…` and `File › Open…`.
- **Cookbook recipes:** five break their numbered lists with an include outside the list item;
  *share-data-sources* turns your own shop-postgres's fields into placeholders, breaking other
  recipes until `just shop` runs again; *careful-production*'s `CREATE ROLE` fails on a second
  walk-through; *slow-query* has no `DROP INDEX` to undo it; *nightly-dump* hard-codes
  `/Users/me`; *test-a-report*'s step 2 gives no command; `just run` needs a build from source,
  which the cookbook's README doesn't say.

### 10. Contributor docs

- **CONTRIBUTING.md** has no getting-started section: the prerequisites (Rust 1.95, `just`,
  Docker, a C and C++ compiler, the Linux headers) are only in the manual's install page.
- **README.md** marks six docs "(proposed)" that are built, and its engine list misses DynamoDB,
  Athena, BigQuery, Trino, Snowflake, Databricks and Redshift.
- **docs/architecture.md** shows 10 of 17 drivers, lacks rows for the mcp, report, insight and
  geometry crates, and lists 20 of about 105 commands.
- **docs/testing.md** has no quick start, and doesn't document `DBROVER_TEST_CLIENTS`,
  `DBROVER_UPDATE_EXPECTED` and the other test variables, the example and cookbook tests, or
  that CI also runs Windows.
- **docs/adding-a-database.md** names moved code (`has_delimiter_command`,
  `dbrover-mcp/src/read_only.rs`) and covers only SQL engines.
- **docs/releasing.md** describes a `CHANGELOG.md` and git-cliff that don't exist.
- **docs/** has 42 design documents and no index; 29 aren't linked from anywhere.

## Factual errors found and fixed

| Page | Said | The code |
| --- | --- | --- |
| data-sources.md | Engines with no per-connection read-only mode: SQL Server to Trino | Also Cassandra, ScyllaDB, BigQuery, Snowflake, Databricks (`dbrover-engine/src/read_only.rs`) |
| data-sources.md | Elasticsearch MCP login needs `read` and `view_index_metadata` | Also the `monitor` cluster and index privileges (`read_only.rs`, `read_only_login`) |
| cloud-services.md | Redshift signs in with a password | Password or AWS IAM (`dbrover-core/src/managed_service.rs`) |
| cloud.md, explorer.md | Server-side catalog search on PostgreSQL, Redshift, SQLite | Also Snowflake and Databricks (`search_catalog` in their drivers) |
| explorer.md | Helpers not offered on Cassandra, Athena, Trino, BigQuery, Redshift | Nor on Snowflake, Databricks, Synapse serverless (`dbrover-sql/src/dialect/capabilities.rs`) |
| explorer.md | **Copy DDL** on PostgreSQL roles; helper list | Also MySQL and MariaDB accounts and roles; **Modify table…** was missing |
| data-search.md | Search from a table | Also a view or materialized view |
| charts.md | **Bars**, **Lines** and **Scatter** buttons | One **Kind** picker of five (`console/chart/mod.rs`) |
| charts.md | Weeks as `date(x, 'weekday 1', '-7 days')` | Puts a Monday in the week before; `date(x, '-6 days', 'weekday 1')` |
| history.md | Export `source` values | Also `activity`, `search`, `dump`, `restore`; `outcome` values added |
| files-parameters.md | Values written into the statement: PostgreSQL … BigQuery | Also Snowflake and Databricks (`parameter_binding`) |
| explain-plans.md, consoles.md | Text plans on SQLite … Trino | Also Snowflake and Databricks (`explain_prefix`) |
| reports.md | **Run from scratch** in the tab | Only `--from-scratch` on the command line (`reports/mod.rs` sends `from_scratch: false`) |
| reports.md | A preview under the files | The run panel's **Preview** |
| reports.md | `[reports]` settings keys | Also `resumable_above` and `kept_runs_total` (`dbrover-store/src/settings.rs`) |
| reports.md | First reference report on `orders`, `unit_price` | The shop has neither; rewritten on `order_lines` |
| reports.md | The several-sources example is "a simpler form" of `battery-flows.toml` | Its columns aren't the example data's; now called a sketch, linking the real file |
| mcp.md | Every tool but `execute` and `run_report` is read-only | `stop_session` is marked destructive too (`dbrover-mcp/src/server.rs`) |
| mcp.md | The copied path on macOS and Linux | On Windows, the installed `.exe` |
| customising.md | Action `drivers` | Also `snowflake` and `databricks` |
| shortcuts.md | Actions with no default key | Also **Search data** |
| troubleshooting.md | Denying the keychain fails with *could not read the saved password* | The explorer and consoles ask for the password instead; only Test connection, reports and MCP fail that way (`dbrover-engine/src/passwords.rs`) |

## A question for the owner

**An assistant's writes ignore a data source's own safety level.** The MCP server's `execute`
checked the project's permissions and schemas, and never the data source's **Safety** setting
(`crates/dbrover-mcp/src/execute.rs`); the only safety check in the crate was `stop_session`'s, on
a Read-only data source (`dbrover-mcp/src/activity.rs`). So a project that allows **Write** could
change a data source that is Read-only in the app, and data-sources.md links the two ideas.
Either the manual should say that the safety level governs consoles and the project's
permissions govern assistants, or `execute` should refuse on a Read-only data source and ask
nothing different on a Careful one.

*Answered 2026-12-07:* **Read-only means the same everywhere.** A Read-only data source refuses
an assistant every change, whatever the project allows; a Careful one keeps the project's
permissions, since nobody is there to confirm during an assistant's call. Fixed in
`fix/mcp-read-only-safety`:
- `ServedProject::changes_on` (`dbrover-mcp/src/project.rs`) is the one check. `execute` and
  `stop_session` go through it, and the transaction that runs changes can't be opened without
  the leave it hands back, so a new tool that writes can't skip it.
- A Read-only data source's connection opens in the engine's read-only mode, as a project that
  only reads does, so the database refuses a change the parser misses.
- The refusal names the data source, says it is Read-only in DbRover and that only a person
  using DbRover can change that; `query` says the same, rather than "use execute".
  `list_data_sources` marks such a data source `read_only`, and the server's instructions name
  them.
- The project's page in Settings lists them when the project allows changes, and no longer
  asks them for an MCP login. The Safety buttons' tooltips say what each level means for
  assistants.
- The manual: mcp.md's new "Safety levels and assistants", and data-sources.md's safety
  levels, server-activity.md and the careful-production recipe link to it.

`run_report` and `explain_report` needed no change: a report's sources only ever read, and its
outputs are files.

Two smaller things the review found in the code, not the docs:

- `dbrover --help` says the MCP server runs "read-only" (`crates/dbrover-app/src/version.rs`),
  which is out of date now that projects can allow writing. *Fixed in
  `fix/help-mcp-permissions`:* the help says an assistant reads, and changes only what the
  project's MCP permissions allow, never on a Read-only data source; aws.md's Redshift section
  said the same "read-only" and is fixed too.
- Explain on Redshift sends `EXPLAIN (FORMAT JSON)`, which Redshift doesn't accept; no Redshift
  case was found in `dbrover-sql/src/dialect/mod.rs`. Not tried against a cluster. *Fixed in
  `fix/redshift-text-explain`:* a console connected to Redshift explains with plain `EXPLAIN`
  (the only option Redshift's documents is `VERBOSE`) and shows the plan's rows, as on
  Athena, and offers no Explain analyse. Still not tried against a cluster; a console that
  hasn't connected yet can't tell Redshift from PostgreSQL.

## Follow-ups

Ordered by reach. None is started.

1. **Screenshots and inline examples on the shop.** Record the feature chapters' screenshots on
   the sample shop instead of the fixture in `screenshots.rs`, then move each chapter's inline
   examples (charts' gallery, the explorer's names, objects, views, users, customising) to the
   shop. The fixture's weekly chart uses the wrong week formula too (`screenshots.rs`, the
   *Revenue by week* query); the manual's text is fixed, the picture is not.
2. **Reorder `reports.md`** as in gap 6, keeping its headings so anchors stay valid, then
   decide whether to split it.
3. **New screenshots worth having:** schema compare (it has none), the import dialog on the
   shop's `new-products.csv`, and the first-query walk-through's chart.
4. **Recipes:** query MongoDB's `crm`; back up and restore the SQLite shop; and the recipe fixes
   in gap 9 (list numbering, undo steps, `share-data-sources`' copy, `careful-production`'s
   role, `test-a-report`'s command, the cookbook README's build note).
5. **The smaller page gaps** in gap 9.
6. **Contributor docs** in gap 10: a getting-started section in CONTRIBUTING.md, README's
   status column and engine list, an index for `docs/`, and the stale paths.
7. **One spelling for menus,** `›` or `→`, across the manual.
8. **The cloud pages' "Not tried yet" lists** gathered into one page, linked from each.
