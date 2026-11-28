# Query Parquet files in S3

*Tried on MinIO, the S3 stand-in in the repository's `docker-compose.yml`, with an access key.
Not tried against Amazon S3 itself; see [What to check first](#what-to-check-first).*

The shop's data team writes old order lines to Parquet files in a bucket, a folder per month.
Ask questions of them where they lie, from a console, without loading them anywhere first.

**You need:** the sample shop (`just shop`), whose **lake** is a DuckDB data source reading the
MinIO test server's bucket `dbrover`, with the access key `dbrover`.

## Steps

1. Expand **lake** in the explorer. It asks for the access key's secret the first time: type
   `dbrover-test`, and keep **Save to keychain** ticked.
2. Expand the bucket, **dbrover**, then `shop` and `archive`. Each month is a folder,
   `month=2026-01` to `month=2026-08`, holding one Parquet file. Expand a file to see its
   columns, read from its footer; **Open data** on it opens a console that reads it.
3. Right-click **lake**, choose **New query console**, and run:

```sql
{{#include ../../../examples/cookbook/parquet-in-s3.sql:query}}
```

The data source, in `data_sources.toml`:

```toml
{{#include ../../../examples/cookbook/data_sources.toml:lake}}
```

## What you should see

Eight rows, one per month, January's 248 order lines coming to 70,509.78 and August's 248 to
71,072.61. `month` is a column although no file holds it: `hive_partitioning` reads it from each
file's folder. The secret key is in the keychain, and DuckDB gets it as a temporary secret,
kept in memory, never written to `~/.duckdb`.

## Variations

- **Amazon S3:** leave **Endpoint** empty and choose **Sign in with** **AWS profile** (or **AWS
  (default chain)**): DbRover signs in with your AWS sign-in, IAM Identity Center included, and
  keeps no secret.
- **Google Cloud Storage and Azure Blob Storage:** the same data source with **Provider** set to
  either, signing in with Application Default Credentials or Microsoft Entra ID.
- **Delta and Iceberg:** a folder holding a Delta table's `_delta_log/` or an Iceberg table's
  `metadata/` shows as a table, *Delta table* or *Iceberg table*, which **Open data** reads with
  `delta_scan` or `iceberg_scan`. The bucket's `warehouse/products` and `warehouse/shop/orders`
  are one of each.
- **Joined with a database:** a [report](archive-in-s3.md) reads the bucket and PostgreSQL in
  one combine step.
- **Writing:** `COPY (…) TO 's3://dbrover/…' (FORMAT parquet)` works on a data source that isn't
  read-only.

## What to check first

With your own AWS account:

- a bucket read with an AWS profile from IAM Identity Center, past the hour its credentials last;
- a bucket in another region than the profile's, with **Region** set;
- a public bucket with **None (public)**;
- Delta and Iceberg tables written by Spark, Glue, Snowflake or Databricks.

## See also

- [Object storage and MotherDuck](../object-storage.md): every field, each provider's sign-in,
  the explorer, and what wasn't tried.

*Walked through with DbRover 0.41 on 2026-11-28, on the sample shop's bucket in MinIO.*
