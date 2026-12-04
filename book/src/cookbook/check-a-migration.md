# Check a migration before it reaches production

A release changes the shop's schema: a wider price, an email address for customers, an index on
visits. Before it reaches production, see exactly what differs between today's schema and the
release's, read the script that would make one into the other, and try that script without
keeping a thing.

**You need:** the sample shop (`just shop`), and a console on **shop-postgres**. Schema compare
works on PostgreSQL.

## Steps

1. Make the release's schema beside today's. Right-click **shop-postgres**, choose **New query
   console**, paste this and choose **Run all** (⇧⌘↵). It makes the schema `shop_next`, with the
   shop's tables as the release leaves them, and no rows:

```sql
{{#include ../../../examples/cookbook/shop-next.sql:next}}
```

2. In the explorer, right-click the database **dbrover** under **shop-postgres** and choose
   **Refresh**: `shop_next` appears beside `shop`.
3. Right-click the schema **shop** and choose **Compare schema…**. A **Schema compare** tab
   opens with `shop`, the schema production has today, on its left.
4. For the right side, pick **shop-postgres** and the schema `shop_next`, and choose
   **Compare**.
5. Choose **Open script in console**. The script that turns `shop` into `shop_next` opens in a
   new console on **shop-postgres**. Nothing has run.
6. To try it without keeping anything, change its last line from `COMMIT;` to `ROLLBACK;` and
   choose **Run all**. Every statement runs on today's tables and rows, and is then undone.

## What you should see

After **Compare**, the list on the left holds the release's three changes:

```text
Tables
  ~ customers
      1 column added
      + column email
  ~ products
      1 column changed
      ~ price: type: numeric(10,2) → numeric(12,2)
Indexes
  + visits_customer_id
      only on the right
```

`~` marks something on both sides that differs, and `+` something only on the right, which the
script adds. `order_lines` isn't listed: it is the same on both sides.

The script is one transaction. It takes the foreign keys off `order_lines` and `visits` first
and puts them back after the tables have changed, so no change trips over a key, and makes the
index last:

```sql
ALTER TABLE shop.customers ADD COLUMN email text;

ALTER TABLE shop.products ALTER COLUMN price TYPE numeric(12,2);

CREATE INDEX visits_customer_id ON shop.visits USING btree (customer_id);
```

Run with `ROLLBACK;` at the end, every statement succeeds and the last tab says `Done`. Choose
**Compare again** in the compare tab: the same three differences, since nothing was kept.

To apply the release for real, leave `COMMIT;` in place; **Compare again** then says **The
schemas are the same.** That changes the shop the other recipes use, and
[Make a slow query fast from its plan](slow-query.md) expects `visits` without an index:
`just shop` loads the shop afresh.

## Variations

- **Two servers:** pick another PostgreSQL data source for the right side, such as staging
  against production. Each side is read on its own data source's connection.
- **Keep the schema in Git:** right-click **shop** and choose **Save schema snapshot…** after
  each release. The file, `shop.schema.toml`, is the same every time the schema is, so a
  `git diff` shows exactly what a release changed, and a side of the compare tab can be a
  snapshot file instead of a live schema.
- **In CI, without a window:** the command line takes the snapshot and compares with it, and
  exits with 1 when the schemas differ, as `diff` does:

  ```sh
  dbrover schema snapshot shop-postgres shop -o shop.schema.toml
  dbrover schema compare shop.schema.toml shop-postgres:shop
  ```

  The second prints *The schemas are the same.* while nobody has changed `shop`.
- **On a careful data source:** running the script asks first, naming the data source, as any
  change to the schema does.

## See also

- [Comparing schemas](../schema-compare.md): what is compared, how the script is ordered, what it
  can't write, and snapshots.
- [Creating and changing tables](../objects.md): the same changes made one at a time from the
  explorer's dialogs.
- [Transactions](../consoles.md#transactions): Auto-commit and Manual commit.

*Checked with DbRover 0.44's `dbrover schema` commands on 2026-12-04, on the sample shop.*
