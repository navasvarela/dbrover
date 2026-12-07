# Make production hard to change by accident

You keep a console open on production next to one on your own copy, and one day an `UPDATE`
meant for the copy runs on production. Make the production data source impossible to mistake
and slow to change, and give the reports you run on it a login that may only read.

**You need:** the sample shop (`just shop`). Here **shop-postgres** stands in for production;
the two data sources below point at the same database.

## Steps

1. Make the login for reports. In a console on **shop-postgres**, open
   [`read-only-login.sql`](https://github.com/navasvarela/dbrover/blob/main/examples/cookbook/read-only-login.sql)
   (**File → Open…**) and run it all:

```sql
{{#include ../../../examples/cookbook/read-only-login.sql:login}}
```

2. Add the data source you change production with. Click **+**, choose **PostgreSQL**, and
   fill in **Name** `shop-production`, **Host** `localhost`, **Port** `55432`, **Database**
   `dbrover`, **User** `dbrover`, **Password** `dbrover`. Pick red for **Colour**: DbRover
   suggests **Careful** for a red data source, and **Make it careful** takes it. **Save**.
3. Add the one you run reports with: **Name** `shop-production (reports)`, the same server,
   **User** `shop_reader`, **Password** `shop-reader`, red, and **Safety** **Read-only**.
   **Save**.
4. Open a console on **shop-production** and run:

   ```sql
   UPDATE shop.products SET price = price * 1.1 WHERE sku = 'B-100';
   ```

5. Open a console on **shop-production (reports)** and run the same statement.

The two data sources, in `data_sources.toml`:

```toml
{{#include ../../../examples/cookbook/configuration.toml:production}}
```

## What you should see

Both data sources' rows in the explorer, their console tabs and a band along the top of each
console are red. Picking red says *Red usually marks production.* beside **Make it careful**.

On **shop-production**, the console's toolbar says **Careful** and the console starts in
**Manual commit** mode. The `UPDATE` stops at a question before anything is sent: **Run on
"shop-production"?**, *"shop-production" is careful, and this statement changes data*, with the
statement under it. **Cancel** leaves the price at 649.00. **Run anyway** would run it in the
console's open transaction, which waits for **Commit**.

On **shop-production (reports)**, the toolbar says **Read-only**, and the `UPDATE` isn't sent at
all: *Refused: this statement changes data, and "shop-production (reports)" is read-only.* A
`SELECT` runs as usual. Behind that check, the login itself may only read: a write the check
can't see, inside a function, is refused by PostgreSQL with *permission denied*.

## Variations

- **MySQL, MariaDB or SQL Server:** the same two data sources; for the login,
  [Users and roles](../users-roles.md) creates one with only `SELECT` from the explorer.
- **The colour alone:** keep a red data source Normal if you want only the warning colour;
  the level is its own setting.
- **For AI assistants:** a data source's [MCP login](../mcp.md#the-mcp-login) gives an assistant
  a login of its own, such as `shop_reader`, whatever you sign in as. **shop-production
  (reports)** stays read-only for an assistant whatever its project allows, while
  **shop-production** follows the project's permissions, since nobody is there to answer
  Careful's question during an assistant's call (see
  [Safety levels and assistants](../mcp.md#safety-levels-and-assistants)).

## See also

- [Safety levels](../data-sources.md#safety-levels): what each level checks, engine by engine.
- [Careful and read-only data sources](../consoles.md#careful-and-read-only-data-sources)
- [Transactions](../consoles.md#transactions): **Manual commit**, **Commit** and **Rollback**.

*Walked through with DbRover 0.41 on 2026-11-28, on the sample shop.*
