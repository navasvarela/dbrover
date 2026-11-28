# Find where a value lives

A customer, Gum Garden Centre, asks for every record the shop holds about them. Their id is
`cust-07`, but nobody remembers every table that names a customer. Search the whole database for
it.

**You need:** the sample shop (`just shop`).

## Steps

1. In the explorer, expand **shop-postgres** and its database **dbrover**, right-click the
   schema `shop`, and choose **Search data…**. A tab opens beside the consoles, searching *In:
   dbrover › shop*.
2. Type `cust-07` in *A value to find*, choose **Whole value**, since an id is a whole column's
   value, and press Enter.
3. Under each table, its matching rows show by their key. **Open row**, or a double-click,
   opens one in a console; **Open all** opens a console with every matching row of the table.

## What you should see

*Searched 4 tables · 3 with matches*, and the three:

| Table | Matches |
| --- | --- |
| `shop.customers` | 1 row in `id` |
| `shop.order_lines` | 60 rows in `customer_id` |
| `shop.visits` | 100+ rows in `customer_id` |

The fourth, `shop.products`, has text columns but no match. A search stops at 100 rows a table,
so `visits` says *100+*: **Open all** pages in all 11,112 of the customer's views. Each table is read once, only
its key and the columns that could hold the value.

## Variations

- **The whole data source:** right-click **shop-postgres** itself to search every schema.
- **A name rather than an id:** **Contains** with `Garden` finds it inside longer text, and
  without **Case**, in any case.
- **A number or a date:** `2026-10-14` finds the order lines of that day in `ordered_on`, and the
  page views of that day in `visited_at`.
- **Some tables only:** **Change…** next to *In* lists the tables, with tick boxes.
- **Engines that bill each read:** on BigQuery, Snowflake, Databricks and Athena, the search says
  what it would read and asks first.

## See also

- [Searching data](../data-search.md): which columns are searched for each kind of value, case,
  limits and safety.

*Walked through with DbRover 0.41 on 2026-11-28, on the sample shop.*
