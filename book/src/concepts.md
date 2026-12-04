# How DbRover fits together

DbRover has a handful of ideas that the rest of this manual takes for granted. This page
explains each in a few lines, says why it is there, and links to the chapter with the details.
If a database word below is new to you, such as *schema* or *transaction*, see
[Words this manual uses](glossary.md).

```text
Project ──────────── groups data sources; decides what AI assistants may use
 └─ Data source ──── a saved connection to one database or server
     ├─ Explorer ─── what is inside: databases, schemas, tables, columns
     └─ Consoles ─── an editor and its results, each on its own connection
         └─ .sql files of yours, with :parameters

Reports, diagrams and the query history read from data sources.
Everything you set up is a text file in the settings folder.
```

## Data sources

A **data source** is a saved connection: which database to reach and how, such as a
PostgreSQL server's host, port, database and user, or a SQLite file's path. Every other feature
starts from one. You make it once, with **+** in the explorer, and from then on it is a name you
click.

- Its password stays in your system's keychain, never in DbRover's files, so the list of data
  sources can be copied, shared or kept in Git without a secret in it.
- A **colour** tints its row, its consoles' tabs and a band along each console, so production
  never looks like your laptop's copy.
- A **safety level** decides what its consoles may change (below).

See [Data sources](data-sources.md), and [Your first query](first-query.md) to make one.

## Projects

A **project** groups data sources, say the ones behind one application: its local database,
staging and production. The explorer shows each project as a header you can fold, so a long
list stays readable. Projects are optional; with none, the explorer lists the data sources on
their own.

A project is also what an AI assistant is given: each project says whether assistants may use
its data sources at all, and how far. Keeping sensitive databases in a project of their own
keeps them apart.

See [Projects](explorer.md#projects).

## The explorer

The **explorer**, down the left of the window, shows each data source as a tree: its databases,
schemas, tables, views, columns, indexes, users and more. Nothing is read until you open a node,
so a server with thousands of tables opens as quickly as a small one. Right-click anything for
what you can do with it: open a table's rows, create or change a table, dump a database, draw a
diagram, search the data.

See [The explorer](explorer.md).

## Consoles

A **query console** is a tab where you write queries and see their results: an editor on top,
the rows underneath. It belongs to one data source and speaks that database's own language:
SQL for PostgreSQL or SQLite, commands for Redis, queries for MongoDB, and so on.

- **Run** (⌘↵) runs the statement the cursor is in; **Run all** (⇧⌘↵) runs the whole console in
  order. One console can hold many queries, and you run the one you are working on.
- Each console has **its own connection**, so a long query in one tab never blocks another.
- Its text is **saved as you type** and comes back the next time you start DbRover.
- Its **transaction mode** is **Auto-commit**, where each change is kept as soon as it runs, or
  **Manual commit**, where changes wait for **Commit** or **Rollback**.

See [Query consoles](consoles.md).

## Files and query folders

A console can also show a **`.sql` file** of yours, from anywhere on disk: a query you keep in a
team's repository, say. Unlike a plain console, a file is saved only when you choose
**File → Save**, so it changes when you mean it to. **Query folders**, at the bottom of the
explorer, list folders of such files, so a team's queries are a click away.

See [Files, parameters and find](files-parameters.md) and
[Query folders](explorer.md#query-folders).

## Parameters

A query you run again with different values can name them with a colon, `:since` or
`:customer`. Running it asks for each value first, and remembers what you typed, so the next run
is Enter. The values are sent apart from the SQL, or quoted, so a value can never change what
the query does.

See [Parameters](files-parameters.md#parameters), and
[A query you run with new values](cookbook/parameterised-query.md) for a worked example.

## Safety levels

Each data source has a **safety level**, set in its dialog:

- **Normal**: changes run when you ask. Only an `UPDATE` or `DELETE` that would change every row
  asks first.
- **Careful**: every change asks first, naming the data source, and new consoles start in
  Manual commit. Made for production, where a mistake is costly.
- **Read-only**: changes are refused. DbRover reads each statement before sending it, and runs
  it in the database's own read-only mode where the database has one.

See [Safety levels](data-sources.md#safety-levels), and
[Make production hard to change by accident](cookbook/careful-production.md).

## Results, charts and exports

A query's rows appear in a **grid** under the editor, 500 at a time, which you can sort, filter,
copy and, for a single table with a key, edit in place. **Chart** draws the same rows as bars,
lines or points without running anything again, and **Export…** writes them to CSV, Excel,
Parquet, JSON and more.

See [Results](consoles.md#results), [Charts](charts.md) and
[Exporting and copying rows](exporting.md).

## Reports

A **report** is a query you run again and again with new values, such as last month's sales,
together with the files it writes each time: CSV, Excel, Parquet or a chart. It lives in a file
of its own, can combine several data sources, even a database with files in a cloud bucket, and
runs from DbRover or from the command line, so a scheduler can run it every month.

Reach for a report when the same question comes back on a schedule, or when its answer goes to
someone as a file. For a one-off question, a console is quicker.

See [Reports](reports.md) and [Last month's sales in Excel, every month](cookbook/monthly-sales.md).

## The query history

Every statement DbRover sends, from a console, a report or an AI assistant, is kept in the
**query history**, with when it ran, how long it took and whether it worked. Find yesterday's
query there, or see what an assistant did.

See [The query history](history.md).

## AI assistants

DbRover can serve a project's data sources to an AI assistant over MCP, the protocol assistants
use to reach tools. By default an assistant may only read, and only in projects you have
allowed. A project can let it change data, and an **MCP login** can give it a database user of
its own with fewer rights than yours.

See [Connecting an AI assistant](mcp.md).

## Settings and your files

Everything you set up is kept in plain text files in one **settings folder**: data sources,
projects, consoles, reports, diagrams, shortcuts. Copy the folder to another machine, or keep it
in Git, and DbRover there has the same setup, without the passwords. **View → Settings…** shows
every choice DbRover offers.

See [Settings](settings.md) and [Where DbRover keeps its files](files.md).
