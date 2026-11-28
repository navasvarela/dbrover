# This year's sales, half of them archived in S3

The shop keeps the last three months of orders in PostgreSQL and moves older ones to Parquet
files in a bucket, a folder per month. The board wants this year's sales by month and category,
all of them. Write one report that reads both halves where they lie and adds them up.

**You need:** the sample shop (`just shop`): **shop-postgres** holds September to November, and
**lake**, a DuckDB data source on the MinIO test server's bucket, holds January to August under
`shop/archive/`. Its settings folder has the report, **Sales this year**.

## Steps

1. Connect **lake** once in the explorer, so its secret key, `dbrover-test`, is saved, and
   **shop-postgres** with its password, `dbrover`. A report's run can't ask for either.
2. Look at the archive: expand **lake** in the explorer down to `shop/archive`. Each month is a
   folder, `month=2026-01` to `month=2026-08`, with one Parquet file.
3. Open [`sales-this-year.toml`](https://github.com/navasvarela/dbrover/blob/main/examples/cookbook/reports/sales-this-year.toml)
   from **Reports** at the bottom of the explorer. Its sources read the archive in the bucket
   where it lies, and the live order lines and the products from PostgreSQL:

```toml
{{#include ../../../examples/cookbook/reports/sales-this-year.toml:sources}}
```

Its combine step, in DuckDB, puts the two halves together and adds them up by month:

```toml
{{#include ../../../examples/cookbook/reports/sales-this-year.toml:combine}}
```

4. Click **Run**. It takes no parameters.

## What you should see

The run writes `sales-this-year-2026.xlsx`, `sales-this-year-2026.csv` and
`sales-this-year-2026.svg`, a stacked bar for each month by category: 44 rows, eleven months
of four categories. January to August come from the bucket, September to November from
PostgreSQL, and the months add up to the shop's own figures: January's four categories to
70,509.78, October's to 68,435.76.

| Month | Category | Net |
| --- | --- | ---: |
| 2026-01 | accessories | 2885.10 |
| 2026-01 | bikes | 56260.24 |
| 2026-01 | clothing | 8357.92 |
| 2026-01 | parts | 3006.52 |
| … | | |
| 2026-11 | parts | 2765.90 |

The run's steps say that the archive was read in place, `read_parquet('s3://dbrover/shop/archive/month=*/*.parquet', hive_partitioning = true)`,
with nothing copied into the run, and that the live source read 720 rows. From the command line
the same report is `dbrover report run sales-this-year`.

## Variations

- **One month of the archive:** `WHERE month = '2026-03'` in the combine reads only that month's
  file, since `hive_partitioning` makes each folder's `month=…` a column DuckDB can skip by.
- **Delta or Iceberg:** a table of either format is a source too, with `format = "delta"` or
  `format = "iceberg"` and the table's folder as `lake`. The bucket's `warehouse/products` and
  `warehouse/shop/orders` are one of each.
- **A real S3 bucket:** the same report, with **lake** signing in with your AWS profile instead
  of an access key; see [Object storage and MotherDuck](../object-storage.md#signing-in).
- **A lake too large for one run:** **Refuse a lake above** on the data source stops a run that
  would read more than it should (see
  [Refusing a lake that is too large](../reports.md#refusing-a-lake-that-is-too-large)).

## See also

- [Lakes in the combine](../reports.md#lakes-in-the-combine): what a lake source reads, and what
  a run may reach.
- [Several sources](../reports.md#several-sources)
- [Object storage and MotherDuck](../object-storage.md)

*Walked through with DbRover 0.41 on 2026-11-28, on the sample shop, from the command line, with
the bucket's key and the database's password from the environment; the report's tab runs the
same worker, and wasn't clicked through.*
