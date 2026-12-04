# Your first query

This chapter takes you from an empty DbRover to the answer to a real question, a chart of it and
a file you can send, in about ten minutes. It runs on a small made-up bike shop kept in a SQLite
file, so you need no database server, no password and no account. Once it works on the shop,
the same steps work on your own databases.

If you have never used a database before, [Words this manual uses](glossary.md) explains the
terms below in a line each, and [How DbRover fits together](concepts.md) explains DbRover's own.

## You need

- DbRover, installed and started (see [Install and first launch](install.md)).
- The shop's script,
  [`shop.sql`](https://github.com/navasvarela/dbrover/blob/main/examples/reports/shop.sql). Open
  the link, click **Download raw file** at the top right of the file, and keep it somewhere you
  will find it, such as your Downloads folder.

**SQLite** keeps a whole database in one ordinary file on your disk, which makes it the
quickest database to try things on: DbRover makes the file, and deleting the file deletes the
database.

## 1. Add a data source

A *data source* is DbRover's name for a saved connection to one database. The shop needs one.

1. Click **+** at the top of the explorer, the panel down the left, or **New data source** on
   the Welcome tab, and choose **SQLite**. The **New SQLite data source** dialog opens.
2. In **Name**, type `shop`.
3. Under **File**, click **New…**. Your system's Save dialog opens: choose a folder, name the
   file `shop.db`, and save. DbRover creates the empty database file and fills in its path.
4. Click **Save**.

**shop** now appears in the explorer. It isn't connected yet: DbRover connects the first time
you open it or run something on it.

![The New SQLite data source dialog](images/sqlite-data-source-dialog.png)

## 2. Load the shop

1. Choose **File → Open…** (⌘O, or Ctrl+O on Linux and Windows) and pick the `shop.sql` you
   downloaded. It opens in a new tab, a *query console*: an editor for queries, tied to the
   **shop** data source, with room for results underneath.
2. Click **Run all** (▷▷) in the console's toolbar, or press ⇧⌘↵ (Ctrl+Shift+Enter).

The script creates two tables, `products` and `order_lines`, and fills them. Numbered tabs above
the results show one result per statement; the last one says `720 rows affected`. The log
console, under the consoles, lists each statement and how long it took.

If a statement fails, its tab is red and the run stops there. The usual cause is running the
script a second time: the tables are already there, so `CREATE TABLE` fails with *table products
already exists*. The shop is loaded; carry on.

## 3. Look around

Click the arrow before **shop** in the explorer, then before **main** and **tables**. You see
`order_lines` and `products`. Expand `products` and then **columns** to see its columns and
their types: an `id`, a `sku`, a `name`, a `category` and a `price`.

If **tables** was already open before you ran the script, it still shows what was there then:
right-click **tables** and choose **Refresh**.

Now look at the rows themselves. Right-click `products` and choose **Open data**. A console
opens with `SELECT * FROM products` already run, and the grid shows eight products, from the
*City bike* to the *Bell*. Click the **price** column's header to sort by price; click it again
to reverse the order.

## 4. Ask a question

Which kind of product brings in the most money? Right-click **shop** in the explorer and choose
**New query console**. Type, or paste:

```sql
SELECT p.category, round(sum(l.amount), 2) AS sales
FROM order_lines AS l
JOIN products AS p ON p.id = l.product_id
GROUP BY p.category
ORDER BY sales DESC;
```

Click **Run** (▷), or press ⌘↵ (Ctrl+Enter). **Run** runs the statement the cursor is in, so a
console can hold many queries and you run the one you are working on.

The summary line says `4 rows`, and the grid shows:

| category | sales |
| --- | ---: |
| bikes | 159078.91 |
| clothing | 24273.12 |
| parts | 8795.06 |
| accessories | 8214.42 |

In words: each order line names a product, `JOIN` looks up that product's category, `GROUP BY`
makes one row per category, and `sum` adds up the amounts in each. Bikes bring in four fifths of
the money.

A mistake shows up in red in place of the rows, with the database's own message. Misspell
`category` and SQLite answers *no such column: p.categry*; correct it and run again.

## 5. Draw it

Click **Chart**, beside **Grid** above the rows. DbRover draws the result as bars, one per
category, without running the query again. Hover over a bar to see its value. **Export ›** in
the chart's toolbar saves the picture as SVG or PNG.

Try another question in the same console. Add this under the first query, put the cursor in it,
and press ⌘↵:

```sql
SELECT strftime('%Y-%m', ordered_on) AS month, round(sum(amount), 2) AS sales
FROM order_lines
GROUP BY month
ORDER BY month;
```

Three rows, one per month: `2026-09` with 66617.16, `2026-10` with 68435.76 and `2026-11` with
65308.59. The chart stays open and redraws for the new result.

## 6. Save the answer

Click **Grid** to see the rows again, then **Export…** in the grid's toolbar. Pick **CSV** or
**Excel**, look at the preview, click **Export…** and choose where to save the file. Open it in a
spreadsheet: the same three months.

There is nothing to save in the console itself. DbRover keeps every console's text as you type,
and opens it again the next time you start DbRover.

## What you have done

You added a data source, ran a script in a console, browsed the tables in the explorer, opened a
table's rows, answered a question with SQL, charted the answer and exported it. Everything else
in DbRover builds on those steps.

Where to go next:

- **Your own database.** [Data sources](data-sources.md) lists every engine and its fields. For a
  database on a server you need its host, port, database name, user and password. Fill them in,
  click **Test connection** to check them before saving, and see
  [Connecting](troubleshooting.md#connecting) if it fails.
- **Keep production safe.** Give a data source a colour and a
  [safety level](data-sources.md#safety-levels), so changes to it ask first or are refused.
- **The cookbook.** [The cookbook](cookbook/README.md) starts from goals, such as a report sent
  every month or a slow query made fast, and runs every recipe on this same shop, on more
  engines.
- **The ideas behind it.** [How DbRover fits together](concepts.md) explains projects, consoles,
  files, parameters, safety levels and reports in a page.
