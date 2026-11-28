# Last night's dump, restored into a scratch database

Somebody ran an `UPDATE` this morning that changed more prices than it should have. Keep a dump
of the shop every night, and restore last night's into a database of its own, so yesterday's
rows are there to compare with, and to copy back from, without touching the live database.

**You need:** the sample shop (`just shop`), and PostgreSQL's client programs on your machine,
`pg_dump` and `pg_restore`, of the server's version or newer: `brew install postgresql@17` on a
Mac, `apt install postgresql-client-17` on Debian and Ubuntu. DbRover finds them, and says how
to install them when it doesn't.

## Steps

1. In the explorer, expand **shop-postgres** › **dbrover**, right-click the schema `shop`, and
   choose **Dump…**. The dialog names the program it will run, *pg_dump 18.6, for a server of
   version 17.11*, and starts on **Custom (.dump)**, one compressed file from which any table
   can be restored on its own.
2. Click **Save…**, and name it `Nightly shop`. **Runs** **Daily**, **At** `02:00` and **Keep**
   `7` are already chosen. Click **Save**.
3. Right-click **shop-postgres**, choose **Saved dumps…**, tick **On here** to run its schedule
   while DbRover is open on this machine, and click **Run now** for the first file.
4. To dump while DbRover is closed, let the system run the saved dump instead. On a Mac, in
   `crontab -e`:

   ```text
   PATH=/opt/homebrew/bin:/usr/bin:/bin
   0 2 * * * /Applications/DbRover.app/Contents/MacOS/dbrover dump run nightly-shop --config-dir /Users/me/dbrover/target/cookbook/settings
   ```

   The `PATH` line is for cron, which looks in `/usr/bin` and `/bin` only: it lets DbRover find
   the `pg_dump` Homebrew installed. On Linux, Debian's and Ubuntu's client packages put it in
   `/usr/bin` already, and the program is `/usr/bin/dbrover`. The password must be in the
   keychain, or come from a [password command](password-command.md).
5. The next morning, right-click **shop-postgres** and choose **Restore…**. Pick last night's
   file, such as `dbrover-2026-11-28-020000.dump`. **A new database** is chosen, named
   `dbrover_restored`, with its four tables ticked and **Leave out owners and privileges** and
   **All or nothing** on. Click **Restore…**, then **Restore**.
6. Expand **dbrover_restored** › `shop` › **tables** in the explorer, right-click `products`, and
   choose **Open data**.

The saved dump, as **Save…** writes it to `dumps.toml` in the settings folder:

```toml
{{#include ../../../examples/cookbook/dumps.toml:dump}}
```

## What you should see

**Saved dumps** shows *Every day at 02:00, …, keeping the newest 7*, and the command that runs it
from a scheduler, `dbrover dump run nightly-shop`. The Restore dialog names its program the
same way, *pg_restore 18.6*, and lists the dump's tables: `shop.customers`, `shop.order_lines`,
`shop.products` and `shop.visits`. It asks once more before writing anything: *Restore
dbrover-2026-11-28-020000.dump into a new database "dbrover_restored" on "shop-postgres"?* The
status bar then says *Restored … into shop-postgres (dbrover_restored)*.

The new database has last night's rows, all 720 order lines and 200,000 page views, beside the
live ones. `dbrover dump run` prints *Dumped to …/dbrover-2026-11-28-020000.dump (2030023
bytes)*, about 2 MB, and exits 0; under cron without the `PATH` line it exits 1, with *pg_dump
was not found* and how to install one.

## Variations

- **Copying a row back:** **Open data** on the restored table, then copy the rows you need and
  paste them into an `UPDATE` on the live data source; or give the restored database a data
  source of its own, **Database** `dbrover_restored`, to write queries across the two.
- **Only the tables that matter:** untick the others in the Restore dialog. A table restored on
  its own comes back with its rows, without its indexes, keys or triggers.
- **MySQL, MariaDB, SQLite and DuckDB:** the same dialogs, with `mysqldump` and `mariadb-dump`,
  and with no program at all for SQLite and DuckDB.
- **macOS's own scheduler:** a `~/Library/LaunchAgents` agent whose `ProgramArguments` are
  `dbrover`, `dump`, `run`, `nightly-shop`; Windows' Task Scheduler runs `dbrover.exe` the same
  way.

## See also

- [Dump and restore](../dump-restore.md): formats, finding the programs, passwords, TLS and
  tunnels, and what a restore asks.
- [Saved and scheduled dumps](../dump-restore.md#saved-and-scheduled-dumps)

*Walked through with DbRover 0.41 on 2026-11-28 on macOS, on the sample shop, with `pg_dump` and
`pg_restore` 18.6: the Dump dialog and **Save…**, `dbrover dump run` with cron's `PATH` and with
Homebrew's, and the restore into a new database. A schedule firing while DbRover is open, and
cron itself, weren't waited for.*
