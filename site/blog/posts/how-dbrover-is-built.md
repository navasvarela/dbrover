---
title: How DbRover is built
date: 2026-12-04
summary: egui for the window, an engine that talks to it only by messages, native drivers behind one trait, results as text, Arrow where many rows move, customisation through files, and an MCP server that checks every request in layers: what each choice is, and why.
author: Juan Miguel Salamanca
category: Design
lede: A window that never waits on the network, drivers that each speak their database's own protocol, values that arrive as text, and an AI assistant's every request checked in layers: what each choice is, and why we made it.
---

DbRover is a desktop app for SQL, NoSQL and cloud databases, written in Rust. A few goals shaped
it from the first commit: it should open in well under a second, stay responsive while a query
runs for an hour, page through a result of any size without loading it whole, let every query be
cancelled, and keep its settings in plain files you can read and keep in Git.

Each decision that would be expensive to reverse is written down as an [architecture decision
record](https://github.com/navasvarela/dbrover/tree/main/docs/adr), with the alternatives it
beat. This post walks through them, and through the code they produced: what each part does, and
what it cost us.

## The shape of it

DbRover is a Cargo workspace of 38 crates. One of them, `dbrover-app`, draws the window. Another,
`dbrover-engine`, owns every socket, file and password. The two never call each other: the app
sends commands, the engine answers with events, and that is all they know of each other.

<figure class="bleed">
  <div class="diagram">
    <!-- include: architecture.svg -->
  </div>
  <figcaption>The window, the engine and what they share. The MCP server and the report worker
    reuse the store, the core and the drivers, without a window.</figcaption>
</figure>

Around those two sits a ring of crates with no I/O in them at all: `dbrover-core` holds the
domain types and the `Connection` trait; `dbrover-sql` and `dbrover-language` split, highlight,
format and classify statements in each database's language; `dbrover-document` reads JSON;
`dbrover-chart`, `dbrover-plan`, `dbrover-diagram` and `dbrover-schema` lay out charts, query
plans, ER diagrams and schema comparisons. Each takes data in and gives data back, so the app
only measures and paints, and each can be tested without a database or a window.

## A window drawn every frame, with egui

The window is [egui](https://github.com/emilk/egui), through `eframe`, with `egui_dock` for the
panels and tabs you can drag around. egui is an *immediate-mode* toolkit: every frame, the app's
code describes the whole window from its state, and egui draws it. There is no tree of widgets
kept alive between frames, and so nothing to keep in step with the state.

We chose it for three reasons. Writing the UI as a function of `AppState` makes it quick to
change and hard to get out of sync. The pieces a database app needs, docking, tabs and a table
that only lays out the rows on screen, exist as maintained crates. And `egui_kittest` runs the
real UI headless, so the app's own tests click through it. It also keeps the whole app in one
language, with no browser engine inside, which is much of why DbRover opens in about a third of a
second.

Immediate mode has a price, and we pay it on purpose. Redrawing everything means the work of a
frame must grow with what is *visible*, not with what is loaded: the grid lays out only the rows
on screen, so a million loaded rows cost a frame no more than fifty. The text editor is the
weakest of egui's widgets, so the console's editor sits behind a widget of its own, where it can
be replaced without touching the rest.

## Two halves that only exchange messages

egui wants each frame finished in a few milliseconds. A database call takes anywhere from a
millisecond to an hour. So the app never calls the database, or anything that might wait: it
hands that to the engine and draws whatever it already knows.

The engine runs on its own multi-threaded `tokio` runtime. The app sends it a `Command` over an
unbounded channel, whose sender works from plain synchronous code. The engine answers with
`Event`s on a second channel, and after each one asks egui to redraw. It does that through a
one-method `Repaint` trait, so the engine crate doesn't depend on egui at all. At the start of
every frame the app drains the events with `try_recv` and applies each to its state.

This rule gives a lot for very little:

- **No locks shared between the UI and the engine.** The app owns its state outright; nothing can
  hold a lock across an `.await` while the window waits on it.
- **Each half can be tested alone.** The app runs against a fake engine, and the engine runs
  headless, driven by commands.
- **Cancelling is ordinary.** A run carries a `RunId`, so an event that arrives after its run was
  cancelled is recognised and dropped.

The cost is discipline: every answer must be an event, errors included, and nothing is ever
returned “directly”. The channels are unbounded, which would be a worry if results flowed freely,
but they don't: the engine reads one page of rows ahead and then waits to be asked for more.

## The path of a query

Here is what happens between pressing **Run** and seeing rows, and what happens when you scroll
to the bottom or change your mind.

<figure class="bleed">
  <div class="diagram">
    <!-- include: query-path.svg -->
  </div>
  <figcaption>From <strong>Run</strong> to rows on screen, then more rows, and a cancel. Solid
    arrows are calls and commands; dashed ones are answers.</figcaption>
</figure>

1. **The console** splits the script into statements with the data source's language, and
   checks them against its safety level: a **normal** data source asks before an `UPDATE` or
   `DELETE` without `WHERE`, a **careful** one before every change. Then it sends
   `Command::Execute`, with a new `RunId`.
2. **The console's session task**, which owns that console's connection, receives it. On a
   **read-only** data source it refuses anything that isn't a read, and runs the rest in the
   database's own read-only mode, so a function that writes is stopped by the server too.
3. **The driver** sends the statement in its database's protocol and hands back a
   `ResultCursor`. The session reads one page of 500 rows from it: plenty to look at, few enough
   to arrive at once.
4. **Two events** go back: `StatementStarted`, with the columns and whether they are rows or
   documents, and `RowsFetched`, with the page and whether there is more. The next frame applies
   them, and the grid draws the rows that fit on screen.
5. **Scrolling** the last row into view sends `FetchMore`, and the session, which kept the cursor
   open, reads the next page. Until then the database holds the rest, not DbRover.
6. **Cancelling** doesn't queue behind the work it cancels: it reaches the session through a
   `watch` channel, and the driver stops the statement out of band, the way its database allows,
   such as PostgreSQL's cancel request or MySQL's `KILL QUERY` from a second connection.

## Native drivers behind one trait

A database *tool* needs things an application rarely does: rows streamed with a way to stop
early, cancellation from outside the running call, the server's notices, every detail of an error
(its code, its position in the statement, its hint), and grace with column types it has never
seen. Generic database layers tend to smooth exactly those away.

So each engine gets its own crate, built on that engine's own Rust client: `tokio-postgres`,
`rusqlite`, `mysql_async`, `tiberius`, `duckdb`, the official ClickHouse and MongoDB clients,
`redis`, ScyllaDB's driver for Cassandra, AWS's SDK, Trino's client protocol, and the REST APIs of
BigQuery, Snowflake and Databricks. Each implements the `Connection` trait from `dbrover-core`,
and the engine holds it as a `Box<dyn Connection>`, so a session never needs to know which
database it is talking to. Drivers whose client blocks, such as SQLite and DuckDB, run on
`spawn_blocking` so they never stall the runtime.

One part of the first design didn't survive contact with practice. It had a driver registry, so a
new engine would need no edits outside its crate. But every engine needs its own section in the
data source file and its own form in the window anyway. So connection *settings* became a closed
enum, `ConnectionConfig`, and opening a connection is one `match` in the engine. Adding an engine
is now a change the compiler guides: add the variant, then fix each place it points at. Once
connected, everything goes through the trait again.

What we accept in return: each driver maps its own types and reads its own catalog. A shared
conformance suite in `dbrover-core`, run by every driver against its own server, keeps them
behaving alike.

## Values as text, documents as Extended JSON, Arrow where it counts

The first sketch had a typed `Value` enum for every cell: integers, decimals, timestamps and so
on. It would have meant a Rust type for every database type, and anything without one (ranges,
intervals, network addresses, enums, composite and extension types) arriving as raw bytes for
DbRover to format itself.

Instead, **a cell is text**: `Option<String>`, with `None` for `NULL`. PostgreSQL statements run
over its simple query protocol, where the server formats every value exactly as `psql` shows it;
SQLite's values are formatted as its shell writes them; and each other engine's in the text form
it gives them. Every type displays correctly, including ones that don't exist yet, with no
decoding code at all. The grid right-aligns cells that look like numbers, and sorts them by value
when both do. Edits go back as literals in the `UPDATE` DbRover writes, and the database converts
them to the column's type: text in, text out.

Document databases stretch that rule without breaking it. A result now has a **shape**, rows or
documents, and each document travels as one cell of **canonical Extended JSON**, MongoDB's JSON
form for every BSON type. Paging, cancelling, the history and the engine's events stay exactly as
they were. The canonical form rather than the relaxed one, because it keeps each value's type: a
64-bit integer is `{"$numberLong": "7"}`, not `7`, so a document edited in the grid goes back with
every type intact. `dbrover-document` reads that text itself, keeping fields in the order written
and numbers as written: `1.10` stays `1.10`, and a 30-digit integer keeps every digit. The console
then flattens documents into columns as pages arrive, `_id` first and each new field at the right.

One path is the exception. When a report loads millions of rows into DuckDB to combine them, text
is a detour: on two million rows of four columns, appending text took 1.00 s and the same rows as
typed Arrow arrays 0.72 s. Several engines already answer in Arrow, or something that reads into
it: DuckDB, ClickHouse, Snowflake and Databricks. So a cursor may also hand out **Arrow
batches**, for a small set of bulk types (booleans, integers, floats, decimals, dates, timestamps
and text), and any other column still arrives as text. Decimals stay exact, nothing is formatted
only to be parsed again, and everything you see on screen is still text.

## Made yours with files, then commands

DbRover should bend to the person using it, without asking them to learn Rust. We open it up in
three levels, built in this order:

1. **Plain files.** `keymap.toml`, `actions.toml` (your own SQL in the explorer's and the grid's
   menus), `snippets.toml`, `theme.toml` and `exports.toml`. A problem in one is listed, never
   fatal; they reload while DbRover runs; and a name or value put into an action's SQL is quoted
   by the database's dialect, never pasted in raw.
2. **External commands.** An action or an export format may run a program of yours, given its
   context as arguments, environment variables and rows on standard input: no shell, a time
   limit, capped output, and never a secret. Only your own settings may define one, so a shared or
   imported file can't.
3. **WebAssembly plugins, later**: sandboxed, through a versioned interface, with only the
   capabilities each declares and you grant. Work on them starts once at least three real needs
   can't be met by the first two levels.

We ruled out two common answers. Native plugins break with every compiler update, since Rust has
no stable ABI, need `unsafe` to load, which the workspace forbids, and take the app down when they
crash. An embedded scripting language would be a second API to design and keep stable, in one
language only. Plugins will also never draw their own UI: they add entries to lists the app draws,
which keeps them small and keeps egui's code inside the app.

## An AI assistant's request, checked in layers

The [Model Context Protocol](https://modelcontextprotocol.io) lets an assistant call tools an
application provides. DbRover's MCP server is the same executable, started by the assistant's
client as `dbrover mcp --project <slug>` and spoken to over standard input and output, so nothing
listens on the network. It reuses the store, the keychain, the drivers and the engine's own
read-only rules, and serves one **project** at a time: a client working on the analytics code
sees the analytics databases and nothing else.

Reading the text of a statement is not enough to know what it does. A `SELECT` can call a function
that writes; a `WITH` can hold a `DELETE`; `SELECT … INTO` creates a table. So every request
passes several layers, and the strongest one the database offers has the last word.

<figure class="bleed">
  <div class="diagram">
    <!-- include: mcp-checks.svg -->
  </div>
  <figcaption>A <code>query</code> call through the MCP server, layer by layer. A call refused on
    the right goes to the log, with the permission it lacked.</figcaption>
</figure>

In more detail:

- **Off until you say so.** A project is invisible to MCP until its settings allow it, and its
  permissions start from global defaults that only allow reading: `read` on, `write`, `schema`
  and `admin` off, 500 rows a call, 30 seconds a statement.
- **The parser.** Each statement is classified by the data source's own language, SQL in its
  dialect, Redis's commands, MongoDB's shell methods or Elasticsearch's requests. Reading and
  changing are separate tools on purpose: `query` only ever reads, and `execute`, the one tool
  marked destructive, lets a client ask you before each change. A statement the parser can't read
  is treated as needing `admin`, because what it does can't be known.
- **The database's own read-only mode.** PostgreSQL and MySQL run each read in a read-only
  transaction that is rolled back; SQLite and DuckDB files are opened read-only; ClickHouse is
  sent its `readonly` setting. A database without such a mode, such as SQL Server, Redis,
  MongoDB, Elasticsearch or Cassandra, is served only through an **MCP login**: a user of its own
  whose grants allow nothing but reading. A database with neither, such as DuckDB in memory, isn't
  served at all.
- **The database's grants, beyond reading.** Once a project allows changes, DbRover's own checks
  can be fooled, since a function can do anything. So the server warns, at start-up, about each
  data source with no MCP login of its own: only a login whose grants the database enforces makes
  the permissions airtight.
- **Everything on the record.** Every statement lands in the query history marked as coming from
  MCP, beside your own, and every call and refusal in the log, so you can always see what an
  assistant did.

## What it adds up to

Most of these choices are the same choice made several times: keep each part ignorant of the
others. The window knows nothing of sockets, the engine nothing of egui, the drivers nothing of
each other, and the layout crates nothing of either. That is what lets DbRover open fast and stay
responsive, lets a new database arrive as one crate and one enum variant, and lets the MCP server
and the report worker reuse the same parts without a window.

The details are all in the open: the [architecture
notes](https://github.com/navasvarela/dbrover/blob/main/docs/architecture.md), the [decision
records](https://github.com/navasvarela/dbrover/tree/main/docs/adr), the [MCP server's
design](https://github.com/navasvarela/dbrover/blob/main/docs/mcp-server.md), and the
[crates](https://github.com/navasvarela/dbrover/tree/main/crates) themselves. If you'd rather see
the result than the design, the [first post](meet-dbrover.html) is a tour of what DbRover does.
