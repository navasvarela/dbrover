# Find the session that blocks everyone, and stop it

The shop's price updates hang. Somebody's transaction holds a lock on a product's row, and every
update behind it waits. Find that session, see what it ran, and end it, rolling back what it
did.

**You need:** the sample shop (`just shop`).

## Steps

1. Make the stuck transaction, as a colleague's forgotten console would. Open a console on
   **shop-postgres**, switch it from **Auto-commit** to **Manual commit**, and run:

   ```sql
   UPDATE shop.products SET price = 699 WHERE sku = 'B-100';
   ```

   The toolbar says *Transaction open*: the row stays locked until the transaction ends.
2. Open a second console on **shop-postgres** and run the update that hangs:

   ```sql
   UPDATE shop.products SET price = 649 WHERE sku = 'B-100';
   ```

   It shows *Running…*, and keeps waiting.
3. Right-click **shop-postgres** and choose **Server activity**.
4. Click the session at the left of the chain, *idle in transaction*, to see its details: its
   statement, how long its transaction has been open, and the session waiting on it.
5. Click **Kill…**, read what it will send, and click **Kill**.

## What you should see

The list draws the waiting session under the one that blocks it, and comes first:

| Application | State | Statement |
| --- | --- | --- |
| DbRover: shop-postgres | idle in transaction | `UPDATE shop.products SET price = 699 WHERE sku = 'B-100'` |
| &emsp;DbRover: shop-postgres (2) | waiting | `UPDATE shop.products SET price = 649 WHERE sku = 'B-100'` |

**Kill…** asks first, naming the session and the data source, and shows the statement it will
send, which checks the session's start time so a new session given the same number is never
the one stopped:

```sql
SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE pid = 26461 AND backend_start = '2026-11-28 17:23:12.020053+00'
```

Then *Ended session 26461.* PostgreSQL rolls back its transaction, the price it set is undone,
and the second console's `UPDATE` goes through at once: *1 rows affected*. The history keeps the
kill as **Activity**, beside the two updates.

## Variations

- **Cancel query instead:** stops a running statement and keeps its session; for a session
  idle in a transaction there is no statement to cancel, so **Kill** is the one.
- **Not your own session:** a login without `pg_signal_backend`, or a superuser's session, can't
  be stopped, and the tab says why; a login that may not see others' statements shows them as
  *hidden*.
- **Careful and read-only data sources:** **Cancel query** asks first on a careful one; on a
  read-only one both buttons are disabled.
- **MySQL, MariaDB, SQL Server and ClickHouse:** the same tab, with each engine's own `KILL`.

## See also

- [Server activity](../server-activity.md): the list, refreshing, and what each engine shows.
- [Cancel query and Kill](../server-activity.md#cancel-query-and-kill)
- [Transactions](../consoles.md#transactions)

*Walked through with DbRover 0.41 on 2026-11-28, on the sample shop.*
