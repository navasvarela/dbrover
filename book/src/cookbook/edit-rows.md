# Fix a few rows by hand, and undo it

The bell's price went up, a bottle cage joins the range, and someone asks to remove the chain.
Make the changes in the grid, as you would in a spreadsheet, see how DbRover keeps a mistake
from being half written, and put a value back from the history.

**You need:** the sample shop (`just shop`), and **shop-postgres**. On PostgreSQL the shop's
foreign keys are enforced, which this recipe relies on.

## Steps

1. In the explorer, open **shop-postgres › dbrover › shop › tables**, right-click `products`
   and choose **Open data**. The grid shows the eight products, and can be edited: the result is
   the whole table, with its key.
2. **Change a value.** Double-click the *Bell*'s `price`, `12.00`, type `14` and press Enter.
   The cell is tinted.
3. **Add a row.** Click **Add row** in the grid's toolbar. A row marked `+` appears at the
   bottom. Type `9`, `A-300`, `Bottle cage`, `accessories` and `15` into its cells.
4. **Delete a row.** Right-click the *Chain*'s row and choose **Delete row**. It is struck
   through.
5. Click **Submit**.
6. Right-click the *Chain*'s row again, choose **Restore row**, and click **Submit** again.
7. Click **History** in the console's toolbar, and select the newest statement that changed the
   *Bell*.

## What you should see

After step 4, the toolbar counts what is waiting: *1 changed cell · 1 new row · 1 deleted row*.
Nothing has reached the database yet; **Revert** would forget it all.

The first **Submit** fails. Order lines refer to the chain, so PostgreSQL refuses to delete it:
*update or delete on table "products" violates foreign key constraint
"order_lines_product_id_fkey" on table "order_lines"*. Submit writes everything or nothing, so
the bell's price and the bottle cage weren't written either: your changes are still in the
grid, waiting.

Without the deletion, the second **Submit** goes through. The grid shows nine products, the
*Bottle cage* among them, and the *Bell* at 14.00.

In the history, the statement that changed the bell shows **Before** `12.00` and **After**
`14.00`. **To put it back** is the `UPDATE` that sets the price to `12.00` again; **Insert into
console** puts it in the console, where ⌘↵ runs it.

## Variations

- **A careful data source** asks before **Submit** writes anything, naming the data source and
  what will happen: *this inserts 1 row, updates 1 edited row*.
- **Several rows at once:** select cells in several rows and click **Delete rows**.
- **Many rows:** for more than a few, a statement in a console, or a CSV file imported into the
  table, is quicker; see [Load a spreadsheet into a table](import-csv.md).
- **To start over**, delete the bottle cage the same way, or run `just shop` to load the shop
  afresh.

## See also

- [Adding, changing and deleting rows](../table-data.md#adding-changing-and-deleting-rows): how
  **Submit** orders its statements, and what makes a result editable.
- [What a statement did](../history.md#what-a-statement-did): the values each change replaced.
- [Safety levels](../data-sources.md#safety-levels): confirmations on careful data sources.

*The refused deletion checked on PostgreSQL 17 on 2026-12-04, on the sample shop.*
