# Make a slow query fast from its plan

Support's screen that shows what a customer looked at on a given day has become slow, and the
`visits` table keeps growing. Find out why from the query's plan, fix it with an index, and read
the plan again to see the fix work.

**You need:** the sample shop (`just shop`), and a console on **shop-postgres**. `visits` has
200,000 page views and no index but its key.

## Steps

1. Right-click **shop-postgres**, choose **New query console**, and paste the query:

```sql
{{#include ../../../examples/cookbook/slow-query.sql:query}}
```

2. With the cursor in the query, choose **Explain analyse** (⇧⌥⌘E, or Shift+Alt+Ctrl+E on Linux
   and Windows). It runs the query and shows its plan as a tree.
3. Read the step marked **Costliest**: a **Seq Scan on visits**, which reads every row and keeps
   the few that match. Hover over it: its filter names `customer_id` and `visited_at`, and *Rows
   Removed by Filter* is in the hundred thousands.
4. Make the index the filter asks for, on the customer, then the time:

```sql
{{#include ../../../examples/cookbook/slow-query.sql:index}}
```

5. Put the cursor back in the query and choose **Explain analyse** again.

## What you should see

Before the index, the costliest step is the scan of the whole table: a **Parallel Seq Scan on
visits** where the server has workers to spare, as the test server does, or a **Seq Scan on
visits**. Hovering over it shows its **Filter** and **Rows Removed by Filter**: it read every row
to keep 122. The plan's line says *Analysed plan · ran in* about 10 ms on the sample's 200,000
rows, and that time grows with the table.

After it, the plan reads the index: a **Bitmap Index Scan on visits_customer_time** finds the
customer's views of the day, and a **Bitmap Heap Scan on visits** fetches those 122 rows, sorted
by the **Sort** above them. It runs in a fraction of a millisecond, and stays that fast as the
table grows. On a larger table, or a narrower question, PostgreSQL may read the index with an
**Index Scan** instead; either way, no step reads the whole table any more.

## Variations

- **Explain without running:** **Explain** (⌥⌘E) shows the plan the database expects, and runs
  nothing, for a statement that changes data or takes minutes.
- **A wrong estimate:** ⚠ in **Actual rows** marks a step that returned ten times more or fewer
  rows than expected; `ANALYZE shop.visits` brings the statistics up to date.
- **To share it:** **Copy text** copies the plan laid out as PostgreSQL's `EXPLAIN` writes it,
  and **Copy JSON** the plan as the database returned it, for a plan visualizer.
- **On a careful data source:** `CREATE INDEX` asks first, like any change to the schema. On a
  table in use, `CREATE INDEX CONCURRENTLY` doesn't block writes while it builds.
- **MySQL, MariaDB, SQL Server, DuckDB and ClickHouse** draw their plans in the same tree (see
  [Each database](../explain-plans.md#each-database)).

## See also

- [Reading query plans](../explain-plans.md): every column, the costliest step, and what each
  database's plan shows.
- [Explain analyse runs the statement](../explain-plans.md#explain-analyse-runs-the-statement)
- [Creating and changing tables](../objects.md): **New index…** from the explorer, for an index
  made with a dialog instead.

*Walked through with DbRover 0.41 on 2026-11-28, on the sample shop.*
