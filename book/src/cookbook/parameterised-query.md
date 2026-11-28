# A query you run with new values

Support asks about one customer's orders in some period every few days, and the next time it is
another customer and another month. Keep the query in one file that asks for the customer and
the dates each time it runs.

**You need:** the sample shop (`just shop`), and a console on **shop-postgres**.

## Steps

1. Right-click **shop-postgres**, choose **New query console**, and paste the query. Each value
   it needs is named with a colon, `:customer`, `:since` and `:until`:

```sql
{{#include ../../../examples/cookbook/customer-orders.sql:query}}
```

2. Choose **File › Save as…** and save it as `customer-orders.sql`, wherever you keep queries:
   a folder of the team's repository, say.
3. Run it. **Parameter values** asks for each value, in the order they first appear. Type
   `cust-03`, `2026-10-01` and `2026-11-01`, and press Enter.
4. Run it again. The dialog starts from the values used last: change the customer to `cust-07`
   and press Enter.

## What you should see

For `cust-03` in October, eleven orders, from order 122 on 1 October (381.96) to order 242 on
31 October (649.73). Two come to 0.00, a sale and its return in the same order. The history
records the statement as typed, followed by a comment with its values:

```sql
-- :customer = 'cust-03', :since = '2026-10-01', :until = '2026-11-01'
```

The tab is the file's: **File → Open…** opens it again later, on any data source, and a change
made in the file elsewhere, by a `git pull`, shows in the tab.

## Variations

- **A `NULL`:** tick **NULL** beside a value. An empty field is an empty string, not `NULL`.
- **A list of values:** a parameter is one value. For several customers, `= ANY(string_to_array(:customers, ','))`
  takes `cust-03,cust-07`.
- **Every month, to a file:** the same query, with `params = { since = "date", until = "date" }`,
  is a [report](../reports.md), which writes Excel or CSV each time it runs.
- **Other engines:** SQLite, DuckDB, MySQL, MariaDB and SQL Server bind each value as a
  parameter; PostgreSQL writes it into the statement as a quoted string, which the database reads
  from its context the same way.

## See also

- [Parameters](../files-parameters.md#parameters): what counts as a parameter, and how values
  reach each database.
- [Opening a `.sql` file](../files-parameters.md#opening-a-sql-file)
- [The query history](../history.md)

*Walked through with DbRover 0.41 on 2026-11-28, on the sample shop.*
