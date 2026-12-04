# The explorer

The explorer shows each data source as a tree. Nothing is loaded until you open it: expanding
a node asks the database for that node's children, and a spinner shows while it waits. Expanding
a data source that isn't connected connects it first.

If *schema*, *index*, *constraint* or *view* are new words to you, [Words this manual uses](glossary.md)
explains each in a line.

Click the arrow before a node, or double-click its name, to expand or collapse it.

## Projects

Projects group data sources, say one per application you work on. Once there is at least one
project, the explorer shows each project as a header you can fold, with its data sources under
it, and the data sources in no project under **No project**. With no projects, it lists the data
sources on their own, as before.

![Data sources grouped into projects, with Move to project open](images/explorer-projects.png)

- **New data source ›** on a project header's menu creates the data source in that project,
  rather than in **No project** to be moved afterwards. It offers the same engines as the **+**
  menu, and the dialog is the usual one. On the **No project** header it means what **+** means.
- **New project…** is in the **+** menu, on every project header's menu, and at the bottom of
  **Move to project**. From **Move to project**, the data source moves into the new project.
- **Move to project ›** on a data source's menu lists the projects and **No project**; the one
  it is in now is marked.
- **Drag a data source onto a header** to move it there. Pick it up by its name and drop it on
  the project you want; the header you are over is outlined while it will take it. Dropping it
  on **No project** takes it out of its project, and dropping it on the group it is already in
  does nothing. Dragging against the top or bottom of the panel scrolls the list, so a project
  further down is still within reach.
- **Rename…** on a project changes only its name.
- **Delete…** on a project moves its data sources to **No project** first. No data source is
  deleted.
- **Project settings…** on a project opens its page in [Settings](settings.md), which sets
  whether, and how, AI assistants may use its data sources; **Copy MCP configuration** copies what an assistant's client needs to connect. See
  [Connecting an AI assistant](mcp.md).

Each project also has a short **slug**, made from its first name: lower case, with hyphens for
spaces (`Web shop` becomes `web-shop`). Hover over a project to see it. Renaming a project keeps
its slug, so whatever refers to it by slug keeps working. A data source belongs to at most one
project, and a project may hold data sources of any colour and engine.

## What the tree contains

**PostgreSQL**

```text
data source
├─ roles                  the server's users and groups (see Users and roles)
└─ database               every database on the server that accepts connections
   └─ schema
      ├─ tables
      │  └─ table
      │     ├─ columns    with their type, "not null" and "primary key"
      │     ├─ indexes
      │     ├─ constraints
      │     └─ triggers
      ├─ views
      ├─ materialized views
      ├─ functions        with their argument types, so overloads are told apart
      └─ sequences
```

**SQLite**

```text
data source
└─ main
   ├─ tables
   │  └─ table
   │     ├─ columns
   │     ├─ indexes
   │     ├─ constraints   primary and foreign keys
   │     └─ triggers
   └─ views
```

**MySQL and MariaDB**, where a database and a schema are the same thing:

```text
data source
├─ users                  the server's accounts that log in, as user@host (see Users and roles)
├─ roles                  the roles granted to them
└─ database               every database you may see, shown as a schema
   ├─ tables
   │  └─ table
   │     ├─ columns    with their type and "not null"
   │     ├─ indexes    with their columns, and whether they are unique
   │     ├─ constraints
   │     └─ triggers
   ├─ views
   ├─ functions
   ├─ procedures
   └─ events          scheduled with CREATE EVENT
```

**SQL Server**, which keeps schemas inside each database, as PostgreSQL does, and lets one
connection browse them all:

```text
data source
├─ logins                   the server's logins (see Users and roles)
├─ server roles
└─ database                 every database the login may open
   ├─ users                 the database's users, each with its login and roles
   ├─ roles                 the database's roles
   └─ schema
      ├─ tables
      │  └─ table
      │     ├─ columns      with their type, length and "not null"
      │     ├─ indexes      with their key columns, clustered or not, and whether unique
      │     ├─ constraints  primary key, unique, foreign key, check and default
      │     └─ triggers
      ├─ views
      ├─ functions
      ├─ procedures
      ├─ sequences
      └─ synonyms           with the object each one names
```

**ClickHouse**, where, as on MySQL, a database holds its tables directly:

```text
data source
└─ database                 every database you may see, shown as a schema
   ├─ tables
   │  └─ table
   │     ├─ columns         with their type
   │     └─ indexes         data-skipping indexes, with their type and expression
   ├─ views
   ├─ materialized views
   │  └─ columns
   └─ dictionaries
      └─ columns
```

A ClickHouse table's primary key is its sort order rather than an index, so it shows in the
table's definition, not under **indexes**. Functions aren't listed: a ClickHouse function belongs
to the whole server, not to one database.

**MongoDB**, where the explorer lists the databases the user may see (`admin`, `config` and
`local` are system ones), and in each its collections:

```text
data source
└─ shop                     a database
   ├─ open_orders           a view
   ├─ orders                a collection, with its estimated number of documents
   │  ├─ _id_               its indexes, each with its keys
   │  └─ status_created     {status: 1, created: -1} · unique
   └─ readings              a time-series collection
```

The number of documents is the server's estimate, from the collection's metadata: DbRover never
counts a collection by reading it. Views and time-series collections show none, since counting
them would read every document. Collections are listed by name, 1,000 at a time, with **Load
more…** after them; in a database with more, the filter box searches every collection's name on
the server. `system.` collections are system ones.

**Open data** on a collection or a view opens a console with
`db.getCollection("orders").find({})` and runs it, in the collection's database. **Show
definition** gives the commands that make it again: `db.createCollection(…)` with its options and
validator, or `db.createView(…)`, then a `createIndex(…)` for each index but `_id`'s.

**Elasticsearch / OpenSearch**, where a cluster has no databases, and the explorer lists what a
search reads from and what makes new indices:

```text
data source
├─ indices
│  └─ orders                an index, with its number of documents (or "closed")
│     ├─ address.city       its fields, from its mapping, by their path, with their type
│     └─ address.city.keyword
├─ aliases
│  └─ orders-live           → the indices it names
├─ data streams
│  └─ logs-web              with its number of backing indices
└─ index templates
   └─ logs                  with its index patterns
```

An object's fields are listed by their path: a field of an object under it (`address.city`),
a `nested` field before its own fields, and a field's other ways of being indexed after it
(`status.keyword`). Indices are listed by name, 1,000 at a time, with **Load more…** after
them; in a cluster with more, the filter box searches every index's name on the server.

**Open data** on an index, an alias or a data stream opens a console with a `match_all` search
of it and runs it, its hits read a page at a time as you scroll.

**Cassandra / ScyllaDB**, where a keyspace holds its tables, as a MySQL database does:

```text
data source
└─ keyspace                 every keyspace you may see
   ├─ tables
   │  └─ table
   │     ├─ columns         the partition key's, then the clustering key's, in key order,
   │     │                  then the rest, each with its type and its part in the key
   │     └─ indexes         its secondary indexes, with the column each is on
   ├─ materialized views    with the table each is a view of
   │  └─ view
   │     └─ columns
   ├─ types                 user-defined types, with how many fields each has
   ├─ functions             with their argument types, so overloads are told apart
   └─ aggregates
```

The keyspaces the servers keep for themselves (`system`, `system_schema`, `system_auth`, …) are
system ones, shown only with the explorer's eye button, **Show system schemas and tables**, on. ScyllaDB keeps a materialized view behind each
secondary index; it is the index's, so it isn't listed among the views. **Open data** on a
table or a view opens a console with `SELECT * FROM keyspace.table` and runs it, its rows read a
page at a time as you scroll. **Show definition** is the server's own `DESCRIBE`: a keyspace's
`CREATE KEYSPACE` alone, a table's `CREATE TABLE` with its indexes and views, and every overload
of a function or an aggregate. Completion offers the keyspaces, tables, views and columns the
explorer has loaded, as for SQL. The **New** and **Drop** helpers write SQL, so they aren't
offered.

**Redis / Valkey**, where the server's numbered databases hold keys, grouped by the data
source's **Key separator** (`:` unless you set another):

```text
data source
└─ db0                      each database that holds keys, with how many
   ├─ user                  the keys that start with user:
   │  └─ 42                 the keys that start with user:42:
   │     ├─ cart            user:42:cart, a hash
   │     └─ name            user:42:name, a string, with its time to live
   └─ plain                 a key with no separator in its name
```

The data source's own database is listed even when it is empty. Each key shows its type's
icon (string, hash, list, set, sorted set, stream, JSON) and, beside its name, its type and
time to live when it has one (`string · TTL 2 h`). **Copy name** copies a key's whole name.

Keys are read with `SCAN`, 1,000 at a time, never with `KEYS`, so listing even a database of
millions of keys never stalls the server. They come in the order the server stores them, not
sorted: **Load more…** at the end of a level reads the next 1,000. A level whose keys fall into
only a few groups may need to read many keys to find its next groups; a page stops after about
100,000 keys and offers **Load more…** rather than keeping you waiting.

In a level with more than 1,000 nodes, typing in the filter box searches every key under it for
that text, ignoring case, on the server, as `SCAN`'s `MATCH`: the level then lists the matching
keys themselves, by their whole names, however deep they are. Clearing the filter brings the
groups back. A smaller level was loaded whole, and is filtered by what is loaded, as the other
engines' levels are.

**DuckDB**, where the database opened (named after its file, or `memory`) is listed with any
attached with `ATTACH`:

```text
data source
└─ database                 the one opened, and attached ones
   └─ schema                main, and any you create
      ├─ tables
      │  └─ table
      │     ├─ columns      with their type and "not null"
      │     ├─ indexes
      │     └─ constraints  primary key, unique, foreign key and check
      ├─ views
      ├─ functions          macros made with CREATE MACRO
      └─ sequences
```

Each kind of object has its own icon and colour, and folders that have been loaded show how many
objects they hold (`tables 5`).

Browsing another PostgreSQL database than the one in the data source's settings opens a
separate connection to that database.

The trees of the other engines are described in their own chapters:
[DynamoDB](dynamodb.md), [Athena and Trino](athena-trino.md), [BigQuery](bigquery.md),
[Redshift](aws.md#amazon-redshift), and a DuckDB data source's
[bucket](object-storage.md).

## The context menu

Right-click an object for what you can do with it:

![The context menu of a table](images/explorer-menu.png)

| Menu item | Shown for | What it does |
| --- | --- | --- |
| **Open data** | Tables, views, materialized views; Redis keys; MongoDB collections; Elasticsearch indices, aliases and data streams; DynamoDB tables and indexes | Opens a new console that reads the object (`SELECT * FROM` it, in SQL) and runs it. |
| **Export data…** | Tables, views and materialized views, on SQL and CQL data sources | Writes every row to a file, in any export format; see [A whole table, from the explorer](exporting.md#a-whole-table-from-the-explorer). |
| **Diagram…** | Schemas, on engines with foreign keys | Picks tables of the schema for an ER diagram; see [ER diagrams](diagrams.md). |
| **Diagram with related tables** | Tables, on engines with foreign keys | Opens a diagram of the table and every table its keys join. |
| **Compare schema…** | Schemas, on PostgreSQL | Compares the schema with another, or with a snapshot; see [Comparing schemas](schema-compare.md). |
| **Save schema snapshot…** | Schemas, on PostgreSQL | Writes the schema to a snapshot file; see [Schema snapshots](schema-compare.md#schema-snapshots). |
| **Import CSV…** | Tables, where the object helpers are offered (below) | Asks for a CSV file and imports it into the table; see [Importing a CSV file](table-data.md#importing-a-csv-file). |
| **Copy name** | Objects inside a schema; roles; Redis keys, MongoDB collections, Elasticsearch indices and templates | Copies the name to use in a query: schema-qualified for tables, views, sequences, indexes and functions (`main."Order Items"`), bare for columns, constraints and triggers. Quoted where needed. |
| **Show definition** | Objects whose source the database keeps (see below) | Opens the source in a tab. |
| **Refresh** | Anything with children | Reloads the node's children and collapses everything below it. |
| **Copy DDL** | Tables, views, materialized views, where the object helpers are offered; PostgreSQL roles; MySQL and MariaDB accounts and roles | Copies the statement that creates it, without the columns the data source's DDL rules leave out; see [Copy DDL](objects.md#copy-ddl). |
| **Generate DDL…** | Tables, schemas and their tables folders, where the object helpers are offered | Opens a tab with their DDL, with the columns, parts and style to write; see [Generate DDL](objects.md#generate-ddl). |

Below those come the object helpers, **New › Table…**, **Modify table…**, **New index…**, **Rename…**,
**Truncate…**, **Drop…** and **Drop index…**, which [Creating and changing tables](objects.md)
describes, and those for views and schemas (**New › View…**, **Edit…**, **Refresh…**,
**New › Schema…**, **Drop schema…**), which [Views and schemas](views-schemas.md) describes. The helpers, **Import CSV…** and
**Copy DDL** are offered only inside the database the data source connects to, and only where
DbRover writes the engine's DDL: not on Cassandra and ScyllaDB, Athena, Trino, BigQuery,
Snowflake, Databricks, Redshift or a Synapse serverless pool.

Last come your own [custom actions](customising.md#actions) that apply to the object. A click
on an object also selects it, and a custom action's shortcut then acts on the object
selected.

A data source's own menu (Connect, New query console, Open saved console, Diagrams, Edit,
Delete and so on) is described in [Data sources](data-sources.md#editing-connecting-and-deleting).

## Definitions

**Show definition** opens a tab with the object's SQL, coloured as a console colours it, which
you can select and copy with **Copy**. **Open in console** puts it in a new console, to change it
and run it there (`CREATE OR REPLACE …`). Several definitions can be open at once, side by side;
they close when DbRover quits, since loading one needs a connection.

![The definition of a view](images/definition.png)

Which objects have one depends on the database:

- **PostgreSQL**: views, materialized views, functions, indexes, constraints and triggers.
- **SQLite**: tables, views, triggers, and indexes created with `CREATE INDEX` (not the ones
  SQLite makes for primary keys and unique constraints).
- **MySQL and MariaDB**: tables, views, functions, procedures, events and triggers, as
  `SHOW CREATE …` gives them. A routine whose source you may run but not read shows a message
  instead.
- **SQL Server**: views, functions, procedures and triggers, as SQL Server stores their source
  (what `OBJECT_DEFINITION` returns), and synonyms. One created `WITH ENCRYPTION`, or that your
  login may run but not read, shows a message instead.
- **DuckDB**: tables, views, macros, indexes and sequences, as DuckDB keeps them. A macro's
  definition is rebuilt from its parameters and body, one `CREATE MACRO` per parameter list.
- **ClickHouse**: tables, views, materialized views and dictionaries, as ClickHouse keeps
  their `CREATE` statement.
- **Elasticsearch and OpenSearch**: an index, as the `PUT /<index>` that makes it again with
  its aliases, mappings and the settings that can be set (not those the server sets itself,
  such as its `uuid` or `creation_date`); an alias, as the `POST /_aliases` that adds it to
  each of its indices; an index template, as its `PUT /_index_template/<name>`. Each runs again
  as written, in a console.

## Query folders

**Query folders**, at the bottom of the explorer, lists folders of `.sql` files you keep
elsewhere, such as the `queries/` folder of a team's Git repository. DbRover only reads these
folders: there is no Git inside DbRover, and you commit, pull and switch branches with Git as
you always do.

- **File › Add query folder…**, or **Add query folder…** on the section's menu (right-click
  **Query folders**), asks for a folder and lists it, open. A folder is listed by its name;
  hover over it to see its path.
- **Remove from list** on a folder's menu forgets it. No file is touched.
- **Reload** on the section's menu reads every folder again.

Under each folder are its `.sql` files, and the subfolders that hold any, however deep: folders
first, then files, each sorted by name. What Git wouldn't show you isn't listed:

- hidden files and folders, such as `.git` and `.idea`;
- inside a Git repository, whatever its `.gitignore` files, `.git/info/exclude` or your global
  Git excludes file ignore, so `node_modules` or `target` are never searched.

Outside a repository a `.gitignore` means nothing, as for Git.

**Click a file** to open it in a console, as **File › Open…** does: on the data source it was
opened on last time, asking the first time if you have more than one, and saved only when you
ask. See [Files, parameters and find](files-parameters.md).

**New query here…** on a folder or subfolder asks for a file name (`.sql` is added if you leave
it out), creates an empty file there and opens it on the data source of the console you were
last in. It never replaces a file of the same name.

The folders are read again whenever DbRover's window comes back to the front, so after a
`git checkout` or `git pull` in a terminal, files the branch adds or removes show when you
switch back, and an open file the branch changed shows its new text (see
[When the file changes elsewhere](files-parameters.md#when-the-file-changes-elsewhere)).

The list is kept in `settings.toml` (see [Where DbRover keeps its files](files.md)), with
folders under your home folder written as `~/…`. With the settings folder synced between
machines, a repository cloned at the same place under each home folder is found on each. A
folder that isn't on this machine stays listed, dimmed, until you clone it there or remove it.

## Reports

Under the data sources, and above the query folders, **Reports** lists the reports in your
settings folder. Click one to open its tab. Right-click **Reports** for **New report**, **Open
the reports folder** and **Reload**, and a report for **Rename…**. See
[The Reports section](reports.md#the-reports-section).

## Filtering

Type in the box at the top of the explorer to filter the tree by name, ignoring case. An object
that matches is shown with everything under it, and the nodes leading to it stay open even if
they don't match themselves. Data sources and projects are matched by name too: a project
whose name matches shows all its data sources, and data sources and projects with nothing
matching are hidden while you type. Under **Query folders**, files whose names match are shown,
with the folders leading to them open, and under **Reports**, the reports whose titles match.

![The explorer filtered by "order"](images/explorer-filter.png)

The filter searches what has already been loaded. A schema with more objects than the explorer
shows at once (below) is the first exception: there, once you stop typing, the database is asked
for the objects whose names contain the text, so the filter finds them all, loaded or not. The
second is a connected PostgreSQL, Redshift, SQLite, Snowflake or Databricks data source, which
is searched whole on the server
and shows what it found under **Found on the server**; see
[Searching a large catalog](cloud.md#searching-a-large-catalog).

## Quick open

**⌘P**, or **View › Quick open…**, opens a box at the top of the window that finds things by a
few letters of their names, wherever they are: the open tabs, the `.sql` files of the query
folders and of **File › Open recent**, the reports, the tables, views, materialized views,
functions and procedures (and the collections and indices of MongoDB, Elasticsearch and
OpenSearch) of every data source, the data sources and the projects. A name
that starts with what you typed comes first; then names whose letters appear in the same order,
with each letter skipped over ending at the start of a word, so `ordit` finds `order_items`.
Type a dot to name the schema too: `pub.ord` finds `public.orders`. Among equal matches, what
you picked lately comes first, then open tabs, files, reports, catalog objects, data sources and
projects. An empty box lists the open tabs, then what you picked lately, which is
remembered with the window's layout.

![Quick open finding order_items from ordit](images/quick-open.png)

↑ and ↓ move through the list, ↵ opens the row, and Esc or a click outside closes the box. The
footer says what ↵, ⌥↵ and ⇧↵ do on the row:

| Row | ↵ | ⌥↵ | ⇧↵ |
| --- | --- | --- | --- |
| Open tab | Brings it to the front | — | — |
| File | Opens it in a console, or brings its console to the front | Opens it in the pane beside | — |
| Report | Opens its tab | — | — |
| Table, view, collection, index | Selects it in the explorer | Opens its data | Shows its definition |
| Function, procedure | Selects it in the explorer | — | Shows its definition |
| Data source | Selects it in the explorer | Opens a new console on it | — |
| Project | Shows it in the explorer | — | — |

Showing something in the explorer brings the explorer to the front, unfolds its project and
the nodes above it, loading them if need be, and clears the filter, which could hide it.

Quick open never connects. It lists the objects of the levels the explorer has loaded, and on a
connected data source whose catalog is searched on the server (PostgreSQL, SQLite, Snowflake,
Databricks and Redshift, as for [Found on the server](cloud.md#searching-a-large-catalog)), it
asks the server too once you stop typing, so objects in levels not loaded yet are found. The
footer names the data sources that were searched on the server, and those that aren't connected,
whose objects show only if the explorer had loaded them.

Type `>` first, or press **⇧⌘P** (**View › Commands…**), to search the menus' commands
instead, with their keys beside them: `>split` finds **Split right** and **Split down**, and ↵
runs the one chosen. Only the commands that can run now are listed, and the custom actions of
`actions.toml` are among them.

## Large schemas

A schema's tables, views, materialized views and sequences load 1,000 at a time on PostgreSQL
and SQLite, in order of name, so a schema of tens of thousands of tables opens as quickly as a
small one. **Load more…** at the end of the list loads the next 1,000. MongoDB collections,
Elasticsearch indices and Redis keys come a page at a time too, as described above for each, and
so do [DynamoDB](dynamodb.md)'s tables and [BigQuery](bigquery.md)'s datasets and tables. The
other databases, and the other levels of the tree, load whole.

## System objects

The explorer hides each database's own objects:

- PostgreSQL's `pg_catalog`, `information_schema` and temporary schemas, and its predefined
  `pg_` roles;
- SQLite's internal `sqlite_` tables;
- MySQL's `mysql`, `information_schema`, `performance_schema` and `sys` databases;
- SQL Server's `master`, `model`, `msdb` and `tempdb` databases, and in every database the
  `sys`, `INFORMATION_SCHEMA` and `guest` schemas and those of the fixed database roles;
- DuckDB's `system` and `temp` databases, and its `information_schema` and `pg_catalog`
  schemas;
- ClickHouse's `system` and `information_schema` databases (in either case), and the
  `.inner` tables where a materialized view without a `TO` table keeps its rows;
- Elasticsearch's and OpenSearch's indices, aliases and data streams whose name starts with
  `.`, hidden data streams, and the index templates the server manages itself (`logs`,
  `metrics` and the like on Elasticsearch).

The eye button next to **+** shows or hides them, for every data source at once.

## When the connection closes

Disconnecting forgets everything the explorer had loaded for that data source. It is loaded
again, fresh, the next time you expand it. **Refresh** does the same for a single node while
connected, which is how you see a table you just created.

A connection can also be **lost**: the server restarted, an administrator ended the session, or
the network or SSH tunnel dropped. DbRover notices when a request fails that way, and, before
using a connection that has sat unused for a minute, by checking that it still answers. The
data source's dot turns red and its tooltip says *Disconnected* and why. The tree stays as it
was, and the next thing you expand or refresh connects again by itself.

## Try it on the shop

With [the sample shop](cookbook/shop.md) loaded (`just shop`):

1. Expand **shop-postgres**, then **dbrover**, **shop** and **tables**. The folder lists four
   tables: `customers`, `order_lines`, `products` and `visits`.
2. Expand `order_lines`, then **constraints**: `order_lines_pkey`, its primary key, and
   `order_lines_customer_id_fkey` and `order_lines_product_id_fkey`, the foreign keys that point
   at a customer and a product.
3. Type `visit` in the filter at the top of the explorer: only `visits` stays under **tables**.
   Clear the filter to see everything again.
4. Right-click `order_lines` and choose **Open data**. A console opens with
   `SELECT * FROM shop.order_lines` already run: the first 500 of its 720 rows.
5. Click **+** and choose **New project…**, name it `Bike shop`, and drag **shop** and
   **shop-postgres** onto its header. Hover over the header: its slug is `bike-shop`.
