# Last month's sales in Excel, every month

Finance wants last month's sales by category as an Excel file on the first of each month. Have
the machine run the report at 6:00 that morning, with the month's dates worked out for it, and
keep a log of each run.

**You need:** the sample shop (`just shop`), whose settings folder has the example report
**Sales by category**, and a machine that runs cron: Linux, or macOS.

## Steps

1. Check the report runs from the command line, for October 2026. From the repository's folder,
   set the variable the cookbook's **shop** data source names its file by, then run it:

   ```bash
   export DBROVER_COOKBOOK="$PWD/target/cookbook"
   dbrover report run sales-by-category \
     --config-dir "$PWD/target/cookbook/settings" \
     --param since=2026-10-01 --param until=2026-11-01 \
     --output-dir ~/reports
   ```

   `dbrover` is the program DbRover installs: `/usr/bin/dbrover` from the `.deb`, and
   `/Applications/DbRover.app/Contents/MacOS/dbrover` on a Mac.
2. Open your crontab with `crontab -e` and add the two lines below, with your own paths. The
   first sets that variable again, since cron doesn't read your shell's profile; the second runs the report at 6:00 on the first of each
   month, from the first of last month to the first of this one:

```text
{{#include ../../../examples/cookbook/monthly-sales.crontab:crontab}}
```

3. On macOS, write the dates with BSD's `date`: `$(date -v-1m +\%Y-\%m-01)` for the first of
   last month.

## What you should see

The command prints each step as it goes, then the full path of each file it wrote, a line each,
and ends with *Finished in 0.1 s.*, with exit code 0:

```text
Sales by category (since = 2026-10-01, until = 2026-11-01), version 96a1407
Source lines: 246 rows, 6.5 KB in 0.0 s
Combine: 13 rows, 509 bytes in 0.0 s
/home/me/reports/sales-by-category-2026-10.xlsx
/home/me/reports/sales-by-category-2026-10.csv
/home/me/reports/sales-by-category-2026-10.svg
Finished in 0.1 s.
```

The Excel file has each product's units, sales, returns and net amount, a subtotal for each
category and a total of 68,435.76 for October. Under cron, the same lines go to `sales.log`, a
run after another. A run that fails says why there and exits with a code that says how: 4 when a
source fails, as when the crontab leaves out the variable:

```text
Failed in source "lines": could not connect to "shop": could not resolve the file: ${DBROVER_COOKBOOK} is not set
```

## Variations

- **A report built on it:** **Net sales by category** reads this report's result instead of a
  data source, so a quarterly summary runs the same way,
  `dbrover report run net-by-category --param since=2026-09-01 --param until=2026-12-01`, and
  its categories always add up to the monthly report's subtotals.
- **A data source with a password:** cron can't type one. Save it in the keychain from the app
  first (on a Mac, cron reads the login keychain while you are logged in), or give the data
  source a [password command](password-command.md).
- **Mailed, not filed:** cron mails what a job prints when the machine sends mail; leave out
  `>> … 2>&1`, and the files' paths arrive in the mail.
- **Windows:** Task Scheduler runs `%LOCALAPPDATA%\DbRover\dbrover.exe` with the same
  arguments.

## See also

- [From the command line](../reports.md#from-the-command-line): every argument, what it prints,
  and the exit codes.
- [Every month, with cron](../reports.md#every-month-with-cron)
- [A report as a source](../reports.md#a-report-as-a-source)

*Walked through with DbRover 0.41 on 2026-11-28 on macOS, on the sample shop: the command, the
crontab's line run in an empty environment as cron runs it, with BSD's `date`, and the quarterly
report. GNU's `date -d` and cron itself firing on the first of a month weren't tried.*
