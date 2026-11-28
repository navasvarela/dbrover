# BigQuery without a surprise bill

*Tried on the BigQuery emulator in the repository's `docker-compose.yml`, for adding the data
source, browsing and querying. The cost guard itself can't be tried there: the emulator ignores
the byte limit. Not tried against BigQuery; see [What to check first](#what-to-check-first).*

On-demand BigQuery bills the bytes a query scans, and a `SELECT *` over a large table bills the
whole table, `LIMIT` or not. Set a limit above which DbRover asks before a query runs, and give
the data source a sign-in that may only read.

**You need:** a Google Cloud project with BigQuery, and `gcloud auth application-default login`
done on your machine. To follow along without one, start the emulator, which takes no sign-in:

```bash
docker compose --profile nightly up -d --wait bigquery
```

## Steps

1. Click **+** and choose **Google Cloud › BigQuery**.
2. Leave **Sign in with** at **Google Cloud**, which uses your Application Default Credentials.
   On the emulator, choose **Emulator** instead, with **Endpoint** `http://localhost:59050`.
3. Fill in **Project** (on the emulator, `dbrover`) and **Dataset** `shop`, so unqualified table
   names resolve there.
4. **Ask above** starts at `1`, in GB scanned. Lower it for a project where a gigabyte is
   already too much, or raise it for one where it is routine.
5. Set **Safety** to **Read-only**, and click **Save**.
6. Open a console on the data source and type a query:

   ```sql
   SELECT name FROM shop.customers ORDER BY id;
   ```

The two data sources, in `data_sources.toml`:

```toml
{{#include ../../../examples/cookbook/cloud.toml:bigquery}}
```

```toml
{{#include ../../../examples/cookbook/cloud.toml:bigquery-emulator}}
```

## What you should see

As you type, the console shows what the query would scan, from BigQuery's dry run: *Will scan
8 bytes* on the emulator's two customers. Running it returns *2 rows · 8 bytes read*, Ada and
Grace on the emulator.

On BigQuery, a query whose dry run says it would scan more than **Ask above** stops at a
question before it runs, *Scan 1.4 GB?*, with **Scan anyway**. Every query DbRover sends also
carries the limit as BigQuery's *maximum bytes billed*, so a query that would bill more than its
estimate is refused by BigQuery itself, unbilled. **Run to file**, exporting every row, reports
and AI assistants can't be asked, so they refuse such a query and say why.

## Variations

- **A sign-in that may only read:** a read-only data source refuses statements that change data
  before they are sent, but BigQuery has no read-only mode of its own. For BigQuery to refuse
  them too, sign in with **Credentials file**: a service account's key with only the **BigQuery
  Data Viewer** and **BigQuery Job User** roles.
- **For AI assistants:** an **MCP credentials file** of its own, with only those roles; it is
  held to the same limit.
- **Capacity pricing:** a project on slots isn't billed by bytes, but the limit still holds its
  queries to what you set.
- **Athena:** its limit stops a query once it passes the bytes, since Athena says what a query
  scanned only as it runs (see [Athena and Trino](../athena-trino.md#what-a-query-costs)).

## What to check first

On a real project:

- the dry run's estimate as you type, and the question above the limit;
- a query refused for its *maximum bytes billed*, and its message;
- signing in with Application Default Credentials and with a service account's key;
- a read-only service account refused an `UPDATE` by BigQuery.

## See also

- [BigQuery](../bigquery.md): every field, the explorer, the emulator, and what wasn't tried.
- [Cost guards](../cloud.md#cost-guards)

*Walked through with DbRover 0.41 on 2026-11-28 on the BigQuery emulator: adding the data
source, browsing, the estimate and the query. The question above the limit, and BigQuery's own
refusal, weren't tried.*
