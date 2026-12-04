# Load a spreadsheet into a table

The shop adds three products, and their details arrive as a spreadsheet. Load them into the
`products` table from a CSV file, check that they are there, and see what happens when a row
can't go in.

**You need:** the sample shop's **shop** data source, the SQLite one, and the file
[`new-products.csv`](https://github.com/navasvarela/dbrover/blob/main/examples/cookbook/new-products.csv)
(**Download raw file** on that page). From a spreadsheet, **File › Save As…** with the CSV format
makes such a file. Without the repository, [Your first query](../first-query.md) makes the
**shop** data source.

## Steps

1. Look at what you are about to load. The file has a header line naming the table's columns,
   then a line per product:

```text
{{#include ../../../examples/cookbook/new-products.csv}}
```

2. In the explorer, open **shop › main › tables**, right-click `products` and choose
   **Import CSV…**, then pick `new-products.csv`. The import dialog opens.
3. Check the dialog: **First line is a header** is ticked and the **Separator** is a comma.
   Under **Columns**, each of the table's columns has found the file's column of the same name.
   The first rows show the three products as they will go in, and there are no warnings.
4. Click **Import**.
5. Check the result in a console on **shop**:

```sql
SELECT category, count(*) AS products
FROM products
GROUP BY category
ORDER BY category;
```

## What you should see

The status bar counts the rows as they go in, then says it imported 3 rows into `products`.
The query returns:

| category | products |
| --- | ---: |
| accessories | 3 |
| bikes | 2 |
| clothing | 3 |
| parts | 3 |

Eleven products, where there were eight. **Open data** on `products` shows the *Bottle cage*,
the *Inner tube* and the *Cycling cap* at the end.

Now import the same file again. This time the database refuses the first row, since a product
with the `id` 9 is already there. The status bar names the line of the file it refused, with
SQLite's message, *UNIQUE constraint failed: products.id*, and says that nothing was imported.
An import is one transaction: the rows that would have fitted aren't kept either, so a failed
import never leaves a table half loaded. Fix the file, or the table, and import it again.

## Variations

- **No ids in the file:** set the `id` column to *(default)* in the dialog's **Columns**, and
  SQLite gives each new row the next id. A file without a header line is matched by position
  instead: untick **First line is a header** and check each column.
- **A semicolon-separated file:** spreadsheets set to a language that writes decimals with a
  comma save CSV files with semicolons. Choose **Semicolon** as the **Separator**, and write
  the prices with a full stop, `7.5`, for the database to read them as numbers.
- **On PostgreSQL:** the same steps load the file into `shop.products` on **shop-postgres**.
  `price` there is `numeric(10,2)`, and a value that isn't a number fails the import with
  PostgreSQL's own message.
- **On a careful data source:** **Import** asks first, and a read-only one refuses it.
- **The other way:** **Export…** in the grid writes rows to CSV or Excel; see
  [Exporting and copying rows](../exporting.md).

## See also

- [Importing a CSV file](../table-data.md#importing-a-csv-file): the dialog, the warnings and
  how values are converted.
- [Adding, changing and deleting rows](../table-data.md#adding-changing-and-deleting-rows): a
  row or two typed straight into the grid instead.

*The rows and the error checked with SQLite on 2026-12-04, on the sample shop.*
