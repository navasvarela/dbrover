# Connecting an AI assistant

DbRover can serve a [project](explorer.md#projects)'s databases to an AI assistant or coding
agent through the [Model Context Protocol](https://modelcontextprotocol.io) (MCP). The
assistant can then list the project's data sources, browse their tables, describe them and run
queries, using the data sources, drivers and saved passwords DbRover already has. Where you allow
it, it can also change data or the schema.

By default an assistant can **only read**. Every read runs in the database's own read-only mode
and is rolled back, and anything that would change data or the schema is refused before it is
sent. Each project can allow more; see [Permissions](#permissions). A data source that is
**Read-only** in DbRover stays read-only for assistants whatever its project allows; see
[Safety levels and assistants](#safety-levels-and-assistants).

> **Data leaves your machine.** Whatever a query returns goes to the assistant, and from there
> to the company that runs its model. Only allow projects whose data you are happy to share
> that way. Keep sensitive databases in projects of their own, or limit a project to some of
> its schemas.

## Setting up a client

### 1. Allow the project

Right-click the project's header in the explorer and choose **Project settings…**: the
[Settings](settings.md) tab opens on the project's page, which is also under **Projects** in its
sidebar. Switch on **Allow MCP clients to use this project**; the change is saved at once. New
projects start with this off, so nothing is ever exposed by accident.

![A project's page in Settings, with writing allowed and a warning about a missing MCP login](images/project-settings.png)

The page also shows the project's **slug**, which is what the client names it by, and has
**Copy MCP configuration**, the next step.

### 2. Copy the configuration

Click **Copy** beside **Copy MCP configuration** on the project's page, or right-click the
project's header and choose **Copy MCP configuration**.

![A project's menu](images/project-menu.png)

DbRover copies the entry an MCP client needs, with this machine's path to DbRover filled in. On
macOS that is the program inside the app bundle, on Linux the AppImage itself, and on Windows
the installed `.exe`:

```json
{
  "mcpServers": {
    "dbrover-analytics": {
      "command": "/Applications/DbRover.app/Contents/MacOS/dbrover",
      "args": ["mcp", "--project", "analytics"]
    }
  }
}
```

### 3. Add it to the client

Paste the entry into the client's MCP settings:
- **Claude Desktop:** Settings › Developer › Edit Config opens `claude_desktop_config.json`.
  Add the `dbrover-…` entry inside its `mcpServers`, then restart Claude Desktop.
- **Cursor:** `~/.cursor/mcp.json`, or `.cursor/mcp.json` in a project folder.
- **Claude Code:** a project's `.mcp.json` takes the same JSON. You can also add the server from
  the command line, with the command and arguments from the copied entry:

  ```bash
  claude mcp add dbrover-analytics -- /Applications/DbRover.app/Contents/MacOS/dbrover mcp --project analytics
  ```

One entry serves one project. For several projects, add one entry per project.

The client starts DbRover itself, as `dbrover mcp --project <slug>`, and talks to it over standard
input and output. The DbRover window doesn't need to be open.

### Another settings folder

The server finds DbRover's settings as the app does, including a folder chosen in **Settings ›
Files** (see [Choosing the settings folder](files.md#choosing-the-settings-folder)), so a
client needs no change after you choose one. When DbRover itself was started with
`--config-dir` or `DBROVER_CONFIG_DIR`, which a client doesn't get, the copied entry adds the
folder to the arguments:

```json
"args": ["mcp", "--project", "analytics", "--config-dir", "/Users/ada/work/dbrover"]
```

On macOS, the first time the server reads a saved password, the system asks whether `dbrover`
may use it, as it does for the app; choose **Always Allow**. Until DbRover's builds are signed,
it asks again after each update.

### 4. Try it

Ask the assistant to list the project's data sources, then to describe a table and query it.
Each statement it runs shows up in the data source's **History**, marked **MCP** (see
[The query history](history.md)).

## What the assistant can do

| Tool | What it does |
| --- | --- |
| `list_data_sources` | The project's data sources: name, engine, colour, `read_only` when `execute` can't change it, and the server version once connected. Also the limits and what the project allows. |
| `list_objects` | One level of a data source's catalog, as the explorer shows it. Each object comes with the `path` that lists its children. A large level, such as a Redis database's keys or a schema of thousands of tables, comes 1,000 objects at a time, with a `next` to ask for the rest; a `filter` keeps the objects whose name contains it, searched by the database. |
| `describe_table` | A table's columns with their types, its primary key, indexes and constraints. |
| `get_definition` | The source of a view, function, trigger or index. |
| `generate_ddl` | The DDL of a table, a schema or a schema's tables folder, by its `path`, without the columns the data source's [DDL rules](objects.md#ddl-rules) leave out, and what went with them (`left_out`). `parts` picks any of `constraints`, `indexes`, `comments`, `partitioning`, `storage` and `sequences`; without it, all but partitioning and storage. |
| `query` | Runs one statement that only reads (on Redis, one command, such as `HGETALL`; on MongoDB, one shell command, such as `db.orders.find({status: "open"})`, whose documents come as canonical Extended JSON; on Elasticsearch and OpenSearch, one request, such as a search, whose hits come as documents, or a `_sql` query; on Cassandra and ScyllaDB, one CQL `SELECT`, whose collections come as JSON; on DynamoDB, one PartiQL `SELECT`, refused if it would read a whole table while the data source's guard is on), and returns its rows as text: as JSON, or with `format` set to `csv`, `markdown` or `jsonl`, as that text, ready to save or paste. |
| `explain` | Shows how the database would run one read statement, without running it. |
| `chart` | Draws one statement that only reads as a chart, bars, lines or a scatter, as the **Chart** tab draws it, and returns it as a PNG the assistant shows you, or with `format` set to `svg`, as SVG text. `chart` takes [a chart's keys](charts.md#the-keys) as a JSON object, such as `{"kind": "bars", "x": "category", "y": "net"}`; a key left out takes the value **Chart** starts with. The statement runs as `query` runs it, under the same row limit: when the limit cuts the rows, the chart draws those it read, and both the picture's last line and the reply say so. |
| `execute` | Runs statements that change something, in one transaction. Only offered when the project allows `write`, `schema` or `admin`, and refused on a data source that is [Read-only in DbRover](#safety-levels-and-assistants). |
| `server_activity` | A data source's sessions as its login may see them, in blocking order: a session waiting on a lock comes after the one holding it, with what it waits for; and what the login can't see. Only offered when the project allows **Server activity**. |
| `stop_session` | Cancels a session's statement, or kills the session, as [Server activity](server-activity.md#cancel-query-and-kill) does, after reading it again so a session that has ended isn't confused with one that took its id. Refused on a data source that is [Read-only in DbRover](#safety-levels-and-assistants); recorded in the history. Only offered when the project allows **Server activity** and **Admin**. |
| `search_data` | Finds the rows that hold a value across a data source's tables, as [Search data](data-search.md) does: each table in a read-only transaction of its own under the time limit, narrowed by the project's schemas and the call's `schemas` and `tables`, the row limit capping the rows over every table. Returns each table that matched with its key, columns and rows, then the tables with no match, that timed out or failed, and that have no column that can hold the value. Refused on BigQuery, Athena, Snowflake, Databricks and Trino; recorded in the history. |
| `list_reports` | The [reports](reports.md) whose data sources are all in the project: each one's name, title, parameters with their types, its data sources, `can_run`, and what keeps it from running; and `may_run`, whether the project lets the assistant run reports at all. Reports that read another project's data sources aren't listed. |
| `report_runs` | The runs a report has kept, newest first: each one's id, when it started, how long it took, how it ended, its parameters, where it was run from, the step that took the longest share of it, and any step that took far longer than its median over the runs kept. `limit` asks for fewer or more than the ten it answers by default, up to a hundred. Also the step that dominates every finished run, where they agree, and the hints the report silences. |
| `report_profile` | One kept run in full: every step with its phases, waits and ranges; what the run measured of itself, such as the worker's peak memory and the DbRover that ran it; the step on the critical path that held it longest; the data funnel, a source at a time — what its engine scanned, what it returned, what the combine used of it, and what the run wrote; and the [hints](reports.md#a-runs-profile) its numbers give, each marked when the report's `quiet_hints` silences it. The widest drop in the funnel is where that source's query should filter. `run` picks a run by its id; the newest kept run otherwise. The same numbers as the **Profile** under a run in the report's tab, and as `dbrover report run --profile`. |
| `compare_report_runs` | Two of a report's kept runs side by side, as [**Compare**](reports.md#comparing-two-runs) in its tab and `dbrover report compare` show them: per step, the change in time, rows, bytes and peaks, with changes past half again marked; the parameters and limits that differ; and whether the report's file changed between them, which is usually the answer when every step moved at once. `before` and `after` are run ids, as `report_runs` gives them. |
| `explain_report` | Plans a report without running it, as [**Explain**](reports.md#explaining-a-report) in its tab and `dbrover report explain` do: each SQL source's statement with the parameters written in and its own database's plan for it, the combine step's plan over the columns the last finished run loaded, each source's estimated bytes beside its data source's limit where its engine estimates, and the hints those plans give. It runs no statement that reads data, so a report can be improved before it is ever run. |
| `run_report` | Runs one of them with its parameters, as **Run** does in its tab: under the report's own limits, each source read-only, its files written to your Downloads folder. Returns how it ended, each step's rows and time, the files' paths and the first rows written (at most the row limit), or the step that failed and, for a limit, which and where to raise it. Cancelling the call stops the run, leaving no file. Only offered when the project allows **Run reports**. |

Of the report tools, only `run_report` does anything: the other four read what the reports
folder and the run history already hold, and `explain_report` asks each database how it would
run a statement without running it. So all four come with **Read**, and a project that doesn't
allow **Run reports** still lets an assistant say why a report is slow and what to change.

Every tool but `execute`, `stop_session` and `run_report` is marked read-only, and `execute`
and `stop_session` are marked destructive. Clients that
ask before running tools can therefore let the others run freely and ask before each `execute`
or `stop_session`.

## Permissions

Each project allows MCP clients some of these. Each one starts at the global default and can be
overridden on the project's page in Settings, and **Reset** goes back to the default. Change the
defaults in **View › Settings… › MCP**; they apply to every project that doesn't override them.

![The MCP defaults in Settings](images/settings-mcp.png)

| Permission | Allows | Default |
| --- | --- | --- |
| **Read** | Browsing the catalog, `SELECT`, `EXPLAIN`, `SHOW` | on |
| **Write** | `INSERT`, `UPDATE`, `DELETE`, `MERGE`, `TRUNCATE` | off |
| **Schema** | `CREATE`, `ALTER`, `DROP`, `COMMENT ON` and other DDL | off |
| **Admin** | Grants, roles and users, databases, server settings, `COPY` to or from files, killing sessions, procedures (`CALL`), and anything DbRover can't parse | off |
| **Run reports** | Running the reports whose data sources are all in the project, with `run_report`. A run reads what its report says, under the report's limits rather than the row limit and statement timeout below. The read-only report tools don't need it | off |
| **Server activity** | Listing a data source's sessions with `server_activity`, other users' statements included (with passwords taken out); with **Admin** too, stopping one with `stop_session`. See [Server activity](server-activity.md#for-ai-assistants) | off |
| **Row limit** | The most rows one call returns; the reply says `"truncated": true` when there were more | 500 |
| **Statement timeout** | How long one statement may run before it is cancelled | 30 s |
| **Schemas** | All, or only the schemas listed: the catalog tools show only those, and statements may only name those | all |

With **Write**, **Schema** or **Admin** on, the assistant gets the `execute` tool. It takes one
or more statements and checks every one before running any. If one needs a permission the
project lacks, the whole call is refused, and the log says which permission was missing.
Otherwise the statements run in one transaction, committed only if they all succeed. The
exception is MySQL and MariaDB, which commit DDL on their own; there the reply says the call
wasn't atomic. `query` still only reads, whatever the project allows.

### Safety levels and assistants

A data source's [safety level](data-sources.md#safety-levels) applies to assistants too, as
far as an assistant can be held to it:

| Level | For an assistant |
| --- | --- |
| **Normal** | The project's permissions decide. |
| **Careful** | The project's permissions decide, as for Normal. Careful asks you before each change in the app, but nobody is there to answer during an assistant's call, so DbRover can't ask. To have an assistant ask, leave the project reading only, or let your client ask before each `execute` (it is marked destructive). |
| **Read-only** | Every change is refused, whatever the project allows: `execute` and `stop_session` answer that the data source is Read-only in DbRover and that only you can change that. Its connection opens in the database's own read-only mode, as for a project that only reads. Reading works as usual, and `list_data_sources` marks it `"read_only": true`. |

So one project can hold a production database you keep Read-only beside a development one an
assistant may change. Its page in Settings lists the data sources that stay read-only when the
project allows changes. A Read-only level is yours to lift: an assistant can't change it, and
the server reads it when it starts.

A run from `run_report` is kept with the report's [runs](reports.md#runs), marked *from MCP*.
**Run reports** is saved as `reports = true` in `projects.toml`, and **Server activity** as
`activity = true`; an older DbRover, from before the setting, refuses a `projects.toml` that
has it, so switch it off before going back to one.

### When permissions change outside DbRover

A `git pull`, a synced folder or an edit by hand can change what `projects.toml` allows. What it
allows less of applies the next time a server starts. What it allows more of (a permission, more
rows, a longer timeout, more schemas, or using a project at all) waits for you: the server goes on
as before, says so in its log, and doesn't start for a project you haven't allowed. The project's
page in Settings lists what is waiting; **Allow** agrees to it, and so does changing anything else
on the page. An imported project waits the same way.

What you agreed to is kept on each computer, in `accepted_settings.toml` in the
[data folder](files.md). A computer that has never run the app has none, and uses `projects.toml`
as it is.

A running server keeps the settings it started with. After changing them, restart the server:
most clients have a button for it, or restart the client.

### How the permissions are enforced

DbRover checks each statement in up to three ways:

1. **DbRover reads the statement first.** It parses it and works out what it does, looking
   inside `WITH` clauses, `SELECT … INTO`, `EXPLAIN ANALYZE` and the rest. It also notices
   well-known functions that end sessions, change settings, read files or reach other servers,
   such as `pg_terminate_backend`, `set_config` and `dblink`, wherever they are called, and
   reads the SQL that a function such as `crosstab` or `query_to_xml` runs. A statement that
   needs a permission the project lacks is refused before it reaches the database. So is one
   DbRover can't parse, unless the project allows **Admin**, since what it would do is unknown,
   and one the database could read differently: when it isn't certain where a comment or a
   string ends, or when it holds a `/*! … */` comment, which MySQL and MariaDB run. The message
   says what to leave out.
2. **When only reading is allowed, the database refuses writes on its own.** Every read runs
   in a read-only transaction that is then rolled back: `BEGIN READ ONLY` on PostgreSQL,
   `START TRANSACTION READ ONLY` on MySQL and MariaDB. SQLite and DuckDB files are opened
   read-only, and ClickHouse is sent `readonly = 2` with every statement. This stops a `SELECT`
   that calls a function which writes, because DbRover can't see inside the function. It doesn't
   stop what a function does beyond the database, such as ending a session or calling another
   server: DbRover refuses the ones it knows, and a login that may not call them stops the rest.
   SQL Server, Redis, MongoDB, Elasticsearch and OpenSearch have no such mode; there, the MCP
   login's grants do this (see below).
3. **The database's own grants,** through an [MCP login](#the-mcp-login). This is the only
   layer that is airtight beyond reading.

Beyond reading, the first layer is all DbRover has of its own, and it can be fooled: a function
or a procedure can do anything, whatever the statement that calls it looks like. That is why
a project's page warns when it allows changes and one of its data sources has no MCP
login.

SQL Server has no read-only transaction, and Redis, MongoDB, Elasticsearch and OpenSearch,
Cassandra and ScyllaDB, and DynamoDB have no read-only session at all, so their data sources
are served to MCP clients only through an [MCP login](#the-mcp-login) whose grants allow
nothing but reading. DynamoDB's is an **MCP profile**, an AWS profile whose IAM policy allows
only reading; see [DynamoDB](dynamodb.md#safety-and-ai-assistants). Athena's is an MCP profile
too, and Trino's a user whose access control allows only reading; see
[Athena and Trino](athena-trino.md). BigQuery's is an **MCP credentials file**, a service
account's key with only BigQuery's viewer and job user roles; see
[BigQuery](bigquery.md#safety-and-ai-assistants). Without one, a data
source isn't served, and the server's log says why when it starts; the project's page lists it
too.

ClickHouse and DuckDB files are served in their own read-only modes, with or without an MCP
login. A DuckDB file is held only while a call runs: between calls, the app or the `duckdb`
command can open it for writing, and a call made while one of them has it open fails with
DuckDB's lock error. A DuckDB database in memory can't be opened read-only, so it isn't served.

All of these are served for reading only: `execute` is refused on them, whatever the project
allows, since DbRover has no transaction to run changes in there.

A data source whose safety level is **Read-only** is served the same way, in the database's
own read-only mode, whatever the project allows (see
[Safety levels and assistants](#safety-levels-and-assistants)).

## The MCP login

A data source can have a second login, used only by `dbrover mcp`. Create a database user with
exactly the grants an assistant should have, then enter it in the data source's dialog
(**Edit…**) as **MCP login** and **MCP password**. Every MCP call then signs in as that user,
and the database enforces its grants, whatever DbRover's own checks miss.

For example, a PostgreSQL role for a project that allows **Write**, with nothing beyond what
that needs:

```sql
CREATE ROLE assistant LOGIN PASSWORD '…';
GRANT CONNECT ON DATABASE shop TO assistant;
GRANT USAGE ON SCHEMA public TO assistant;
GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO assistant;
```

On SQL Server, a login that can only read the database is a login, a user for it, and the
`db_datareader` role:

```sql
CREATE LOGIN assistant WITH PASSWORD = '…';
-- In the data source's database:
CREATE USER assistant FOR LOGIN assistant;
ALTER ROLE db_datareader ADD MEMBER assistant;
```

On ClickHouse, a user with the `readonly` setting can read and nothing else:

```sql
CREATE USER assistant IDENTIFIED BY '…' SETTINGS readonly = 2;
GRANT SELECT ON shop.* TO assistant;
```

Use `readonly = 2`, not `1`: DbRover sends a few settings with every request (how errors and
decimals are written), which `readonly = 1` refuses, so such a user couldn't connect. Both
refuse every change.

On Redis, Valkey and Dragonfly, an ACL user that may only read:

```text
ACL SETUSER assistant on >… ~* +@read
```

Add `+select` when the data source's database isn't 0, so the user may choose it, and `+info`
if you want **Test connection** and `list_objects` to name every database that holds keys;
without it, they show the data source's own. DbRover classifies each command by the flags the
server gives it, so a command that writes is refused before it is sent, and the ACL refuses
it again. Scripts (`EVAL`, `FCALL`) count as writes, so only their read-only forms (`EVAL_RO`,
`FCALL_RO`) run.

On MongoDB, a user with only the `read` role on the data source's database:

```text
db.adminCommand({createUser: "assistant", pwd: "…", roles: [{role: "read", db: "shop"}]})
```

Leave **Auth database** empty when the user is made in `admin`, as here. DbRover classifies each
command by its method, so `insertOne` or `deleteMany` is refused before it is sent, and the
server refuses it again; `$where`, `$function` and `$accumulator`, which run JavaScript, and any
`db.runCommand` outside a short list of reads count as administration, which an MCP project
never allows.

On Elasticsearch, a user whose role has the cluster's read-only `monitor` privilege, and `read`,
`view_index_metadata` and `monitor` on the indices it may search (`monitor` lists the indices
and their counts, and lets **Cancel** find the user's own tasks):

```text
PUT /_security/role/assistant
{ "cluster": ["monitor"], "indices": [{ "names": ["orders*", "logs-*"], "privileges": ["read", "view_index_metadata", "monitor"] }] }

PUT /_security/user/assistant
{ "password": "…", "roles": ["assistant"] }
```

A data source that signs in with an API key takes a second API key, made with the same
privileges, as its **MCP password**: the key says who it is, so the **MCP login** is only its
name. OpenSearch's security plugin grants the same through its own action groups:
`cluster_monitor`, and `read` and `indices_monitor` on the indices, with
`indices:admin/mappings/get` for an index's fields. DbRover classifies each
request by its method and path, so a `_delete_by_query` or a `PUT` of a document is refused
before it is sent, and the server refuses it again; any path DbRover doesn't know, other than a
`GET`, counts as administration, which an MCP project never allows.

On Cassandra and ScyllaDB, a role that may log in, with the `SELECT` permission alone, on the
keyspaces the assistant may read (or `ALL KEYSPACES`):

```sql
CREATE ROLE assistant WITH PASSWORD = '…' AND LOGIN = true;
GRANT SELECT ON KEYSPACE shop TO assistant;
```

DbRover classifies each CQL statement by what it starts with, so an `INSERT`, a batch or a
`TRUNCATE` is refused before it is sent, and the server refuses it again; a statement that
doesn't start as a CQL statement is refused as unknown. CQL has no `EXPLAIN`, so `explain`
is refused on these data sources.

The MCP password is kept in the keychain under its own entry, separate from the data source's
password. If it is missing, the server refuses to connect; it never falls back to the data
source's own login. Clear the **MCP login** field to remove it, together with its password.

SQLite files have no logins, so for them DbRover's own checks are all there is.

## What DbRover records

- **The log.** Every call is a line with the project, data source, tool and the kind of
  statement. Refusals are logged with their reason, and with `missing_permission` when the
  project lacked one. The server logs to its own daily files, `dbrover-mcp.YYYY-MM-DD.log`,
  next to the app's (see [Where DbRover keeps its files](files.md)). It also logs to standard
  error, which most clients keep in their own logs.
- **The query history.** Every statement the server sends to a database is in the data
  source's history, marked **MCP** with the assistant's name, beside your own. The History
  window can show just those, and export them (see [The query history](history.md)).

## When it doesn't work

The client's log for the server shows what DbRover said when it stopped:

- **"there is no project with the slug …"**: the `--project` doesn't match any project's
  slug. The message lists the slugs there are. Copy the configuration again.
- **"… is not allowed for MCP clients"**: switch on **Allow MCP clients to use this project** on
  the project's page in Settings, as in step 1.
- **"nobody has agreed to that on this computer"**: `projects.toml` was changed outside DbRover,
  or the project was imported. Choose **Allow** on the project's page in Settings, then restart
  the server. See [When permissions change outside
  DbRover](#when-permissions-change-outside-dbrover).
- **"the MCP login … has no saved password"**: set the **MCP password** in the data source's
  dialog.
- **"the password command isn't trusted to run yet"**: the data source gets its password
  [from a command](data-sources.md#password-from-a-command), which the server only runs once
  you have trusted it in DbRover. Connect to the data source in DbRover once, choose
  **Run and connect**, then restart the server.
- **"the data source's settings changed since you last accepted them"**, or **"the data source is
  new on this computer"**: `data_sources.toml` changed outside DbRover, and the server can't ask
  you about it. Connect to the data source in DbRover once, look at the settings it shows, choose
  **Connect**, then restart the server. See
  [When settings change outside DbRover](data-sources.md#when-settings-change-outside-dbrover).
- **"… is Read-only in DbRover, so MCP clients can't change it"**: the data source's
  [safety level](data-sources.md#safety-levels) is Read-only. That is the reply to `execute`
  or `stop_session`, not a reason the server stops. Change the level with **Edit…** on the data
  source, then restart the server, if an assistant should change it.
- **"unknown argument"**: the client's `args` have a typo; each one is checked.
- **"the settings folder chosen in Settings, …, isn't there"**: the folder you chose is on a
  drive that isn't connected, or was moved. Connect it, or choose another in **Settings ›
  Files**. The server stops rather than serve the default folder's projects.

The server reads `projects.toml`, `data_sources.toml`, `trusted_commands.toml` and
`accepted_settings.toml` when it starts. After changing any of them, restart the server.

## Try it on the shop

With [the sample shop](cookbook/shop.md) loaded (`just shop`), and an assistant whose client speaks MCP:

1. Make a project named `Shop` (**+ › New project…**) and drag **shop** and **shop-postgres**
   onto its header. Its slug is `shop`.
2. Right-click **Shop**, choose **Project settings…**, switch on **Allow MCP clients to use this
   project**, leave the rest as it is, so the assistant may only read, and click **Save project
   settings**. Click **Copy** beside **Copy MCP configuration**, and add the entry to your
   client as [Setting up a client](#setting-up-a-client) says.
3. Ask the assistant for the shop's net sales by month. It lists the data sources, looks at
   `order_lines` and runs a query: September 66,617.16, October 68,435.76 and November 65,308.59.
4. Ask it for the three customers who bought most: Hazel Hotels (18,094.75), Cedar Cycles
   (17,418.88) and Alder Bakery (17,154.86), from **shop-postgres**, which has the names.
5. Ask it to delete the bell, since it never sells. The project only allows reading, so the
   statement is refused before it reaches the database.
6. Open **History** on **shop-postgres**: each of the assistant's statements is there, marked as
   coming from MCP, with the assistant's name.
