# Test a report before it ships

A team keeps its reports in a Git repository, and a change to one of them, a new column or a
rewritten join, should never reach finance with different numbers by accident. Have CI run each
report on a small fixture database on every pull request, and compare the CSV it writes with the
one checked in.

**You need:** a repository on GitHub for the reports, laid out as below, and the sample shop's
files to start it from: the report
[`sales-by-category.toml`](https://github.com/navasvarela/dbrover/blob/main/examples/reports/sales-by-category.toml),
the fixture [`shop.sql`](https://github.com/navasvarela/dbrover/blob/main/examples/reports/shop.sql)
and the expected
[`sales-by-category-2026-10.csv`](https://github.com/navasvarela/dbrover/blob/main/examples/reports/expected/sales-by-category-2026-10.csv).

```text
reports/sales-by-category.toml
settings/data_sources.toml
test/shop.sql
test/expected/sales-by-category-2026-10.csv
.github/workflows/reports.yml
```

## Steps

1. Write `settings/data_sources.toml` with the data source the reports name, `shop`, as a SQLite
   file whose path the job gives it:

```toml
{{#include ../../../examples/cookbook/test-a-report/data_sources.toml:data-sources}}
```

2. Write `test/expected/sales-by-category-2026-10.csv` from a run you have checked by hand: run
   the report on the fixture with `--output-dir test/expected`, open the file, and commit it.
3. Add the workflow as `.github/workflows/reports.yml`:

```yaml
{{#include ../../../examples/cookbook/test-a-report/reports.yml:workflow}}
```

4. Open a pull request.

## What you should see

The job **test** installs DbRover, makes the fixture, runs the report and prints the files it
wrote, and passes while the report writes what was checked in. Change the report so its numbers
change, such as a `net` that leaves out returns, and the job fails at `diff`, printing each row
that differs:

```text
> Total parts,,,145,3515.78,394.22,3515.78
> Total,,,407,78310.56,9874.80,78310.56
```

A change meant to change the numbers commits the new expected file with it, and the pull
request shows the rows that moved.

## Variations

- **Every report:** a loop over `reports/*.toml`, each with its own parameters and expected
  file, or one step per report.
- **A server engine:** a service container in the job (`services: postgres:`), the fixture
  loaded with `psql`, and the data source's host `localhost`; its password as a
  [password command](password-command.md), `printenv` `SHOP_PASSWORD`, trusted in the job's
  `trusted_commands.toml` (see [Passwords](../reports.md#passwords) in Reports).
- **The version that ran:** `--json` prints the run's events, whose `started` names the report
  file's Git blob id as `version`.
- **Other CI:** the steps are shell commands; GitLab CI, Jenkins and the rest run them the same
  way.

## See also

- [In CI](../reports.md#in-ci): a job that runs a report and keeps its files.
- [Exit codes](../reports.md#exit-codes)

*Walked through with DbRover 0.41 on 2026-11-28: the job's commands, run by hand on macOS in a
repository laid out as above, passing, and failing on a report whose net left out returns. The
workflow itself hasn't run on GitHub.*
