# Words this manual uses

The database words this manual uses, in a line or two each, with an example from
[the sample shop](cookbook/shop.md) where one helps. DbRover's own ideas, such as data sources,
consoles and safety levels, are in [How DbRover fits together](concepts.md).

## Databases and what they hold

**Database.** An organised store of data that programs read and change through a database
server, or, for SQLite and DuckDB, through a file. The shop is one database.

**Database server.** A program, often on another machine, that holds databases and answers
queries over the network: PostgreSQL, MySQL, SQL Server, MongoDB and others. You reach it by
its *host* (a name such as `db.example.com`, or `localhost` for your own machine) and *port* (a
number such as `5432`).

**Engine.** Which kind of database it is: PostgreSQL, SQLite, MongoDB and so on. Each has its
own features and its own dialect of SQL.

**Schema.** A named group of tables inside a database, like a folder. The shop on PostgreSQL
keeps its tables in the schema `shop`, so its products are `shop.products`. SQLite has one
schema, `main`.

**Table.** Rows of data that all have the same columns: `products` has one row per product.

**Column.** One piece of information every row of a table has, with a *type*: `price` is a
number, `name` is text, `ordered_on` is a date.

**Row.** One entry in a table: one product, one order line.

**NULL.** A value that is missing or unknown, which is not the same as zero or empty text.
DbRover shows it in grey italics.

**Primary key.** The column, or columns, whose value names exactly one row, such as a product's
`id`. DbRover needs one to let you edit a table's rows in the grid.

**Foreign key.** A column that points at another table's primary key: an order line's
`product_id` names the product it sold. DbRover follows these from row to row, and draws them as
lines in [ER diagrams](diagrams.md).

**Index.** A lookup structure the database keeps beside a table so it can find rows by a column
without reading the whole table. Adding the right one can make a slow query fast; see
[Make a slow query fast from its plan](cookbook/slow-query.md).

**View.** A saved query that you can read like a table. A **materialized view** also stores its
rows, and is refreshed when you ask.

**Collection** and **document.** What MongoDB, Elasticsearch and similar databases hold
instead of tables and rows: a document is a record in JSON, whose fields can hold other
documents and lists.

## Queries

**SQL.** The language most databases are queried in. `SELECT` reads rows; `INSERT`, `UPDATE`
and `DELETE` change them; `CREATE`, `ALTER` and `DROP` change the tables themselves.

**Query** and **statement.** A statement is one instruction to the database, usually ending
with a semicolon. A query is a statement that reads, such as a `SELECT`. A console can hold
many statements; **Run** runs the one the cursor is in.

**Result.** The rows a query returns, which DbRover shows in a grid.

**Join.** Combining rows of two tables where their columns match: each order line with its
product's name and category.

**Group by** and **aggregate.** Collapsing rows into one per group, with a total, count or
average for each: sales per category.

**Parameter.** A named value in a query, such as `:since`, that is filled in when it runs; see
[Parameters](files-parameters.md#parameters).

**DDL.** The statements that define tables and other objects (`CREATE TABLE`, `ALTER TABLE`):
the *data definition language*. DbRover writes them for you when you create or change a table in
a dialog.

**Query plan.** The steps the database chooses to run a query: which indexes it uses and in
which order it joins. See [Reading query plans](explain-plans.md).

## Changing data safely

**Transaction.** A group of changes that are kept together or not at all. **Commit** keeps
them; **rollback** throws them away as if they never ran. In **Auto-commit** mode each statement
is its own transaction, committed as soon as it succeeds.

**Lock.** What a database takes on rows or tables while a transaction changes them, so two
changes don't collide. A transaction left open can hold locks that make everyone else wait; see
[Find the session that blocks everyone](cookbook/blocking-session.md).

**Session.** One connection's life on the server, with its own transaction and settings. Each
DbRover console has its own.

**Dump** and **restore.** A dump writes a database, its tables and their rows, to a file;
restoring loads that file into a database. See [Dump and restore](dump-restore.md).

## Connecting

**Connection.** An open line between DbRover and a database, over which it sends statements and
receives rows.

**User**, **role** and **grant.** The name a connection signs in as, and what it may do. A
*role* is PostgreSQL's word for users and groups of them; a *grant* gives a role a right, such as
reading a table. See [Users and roles](users-roles.md).

**TLS.** Encryption for the connection, so nobody on the network can read your queries or
passwords. Cloud databases usually require it. See [TLS](data-sources.md#tls).

**SSH tunnel.** A way to reach a database that only accepts connections from inside its own
network, by connecting through an SSH server that can reach it. See
[SSH tunnels](data-sources.md#ssh-tunnels).

**Keychain.** Your system's store for passwords: Keychain on macOS, the Credential Manager on
Windows, the Secret Service (GNOME Keyring, KWallet) on Linux. DbRover keeps passwords there.

**IAM** and **OAuth.** Ways of signing in with a cloud account instead of a database password,
such as AWS IAM, Google Cloud or Microsoft Entra ID. See [Cloud sign-in and costs](cloud.md).

## Kinds of database

**Relational database.** One that stores tables with fixed columns and is queried in SQL:
PostgreSQL, MySQL, MariaDB, SQLite, SQL Server, DuckDB.

**Data warehouse.** A database built to read and add up very large tables, usually in the
cloud and billed by what each query reads: BigQuery, Snowflake, Databricks, Athena, ClickHouse.

**Key-value store.** A database that maps keys to values, read one key at a time: Redis,
Valkey and Dragonfly, and DynamoDB.

**Object storage.** Files kept in a cloud *bucket*, such as Amazon S3, which DuckDB can query
in place when they are Parquet or CSV files. See [Object storage and MotherDuck](object-storage.md).

**Parquet.** A file format for tables that stores each column together and compressed, read by
data tools and warehouses.
