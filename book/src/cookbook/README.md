# The cookbook

The rest of this manual describes one feature per chapter. The cookbook starts from a goal
instead, such as last month's sales in an Excel file every month, or a slow query made fast,
and walks you through to a result you can check. Every recipe runs on the same made-up data,
[the sample shop](shop.md), so its numbers are the ones you should see.

## A recipe

Each recipe has the same sections, in this order:

- **The goal**, in a sentence or two under the title.
- **You need**: the data sources, programs or accounts the steps use.
- **Steps**, numbered, each one something to click, type or run.
- **What you should see**, with the numbers the sample shop gives.
- **Variations**: the same goal on another engine, or a step done another way.
- **See also**: the chapters that describe each step in full.

A recipe on a cloud service says under its title what it was tried on. Some couldn't be tried
without an account on the service; they say so there, and end with what to check first.

What a recipe asks you to copy, a query, a report or a line of settings, is a file in the
repository's
[`examples/cookbook`](https://github.com/navasvarela/dbrover/tree/main/examples/cookbook)
folder, and DbRover's tests run those files, so the text on the page is the text that was run.

## The recipes

- [Configuration](configuration.md): an SSH tunnel, a password manager, a production data source
  that is hard to change by accident, and data sources shared without their passwords.
- [Querying](querying.md): a question turned into a chart, a query that asks for its values, a
  slow query made fast from its plan, and a value found wherever it lives.
- [Working with data](data.md): a spreadsheet loaded into a table, and rows fixed by hand
  and put back.
- [Reports](reports.md): a monthly Excel file run by cron, one report over a database and a
  bucket, and a report tested in CI.
- [Cloud](cloud.md): RDS and Aurora with IAM sign-in, Parquet files in S3, and BigQuery,
  Snowflake and Databricks without a surprise bill.
- [Operations](operations.md): last night's dump restored beside today's data, the session
  that blocks everyone found and stopped, and a migration checked before it ships.

## Loading the sample shop

From a clone of the [repository](https://github.com/navasvarela/dbrover), with Docker running:

```bash
just shop
```

It starts the PostgreSQL, MongoDB, MinIO and SSH test servers of the repository's
`docker-compose.yml`, loads the shop onto them and into a SQLite file, and writes a settings
folder with a data source for each. Then open DbRover on that folder, apart from your own data
sources:

```bash
just run --config-dir "$PWD/target/cookbook/settings"
```

The first time each data source connects, it asks for its password: `dbrover` for every one,
and `dbrover-test` for the bucket's secret key. **Save to keychain** keeps them for the next
time, and running `just shop` again keeps them too, since its data sources keep their IDs.
`just shop` needs the `sqlite3` program, which macOS and most Linux systems have; on Windows,
run it from Git Bash.

Some recipes change the shop: an index, a role, a price. Run `just shop` again to load it
afresh; it leaves roles in place, so a recipe that makes one says how to drop it.

Without the repository's servers, [The sample shop](shop.md) says how to make each part of the
shop in DbRover's own consoles.
