# From a question to a chart

Sales asks who the shop's best customers are, month by month, and wants a picture for the
monthly meeting. Answer it with one query, see it as a chart, and save the chart as a picture.

**You need:** the sample shop (`just shop`), and a console on **shop-postgres**.

## Steps

1. Right-click **shop-postgres**, choose **New query console**, and paste the query. The comment
   block above it, starting with `[chart]`, says how to draw its result:

```sql
{{#include ../../../examples/cookbook/top-customers.sql:query}}
```

2. Run it (⌘Enter, or Ctrl+Enter on Linux and Windows).
3. In the chart's toolbar, choose **Export › PNG at 2×…** and save the picture.

The query is in the repository as
[`top-customers.sql`](https://github.com/navasvarela/dbrover/blob/main/examples/cookbook/top-customers.sql);
**File → Open…** opens it in the console as it is.

## What you should see

The result opens on **Chart** rather than **Grid**: a bar for each month, each made of its three
best customers' net sales stacked on each other, with a legend naming the seven customers who
reach a top three. **Grid** shows the rows themselves:

| month | customer | net |
| --- | --- | ---: |
| 2026-09 | Juniper Joinery | 7369.47 |
| 2026-09 | Cedar Cycles | 6826.55 |
| 2026-09 | Hazel Hotels | 6566.34 |
| 2026-10 | Ivy Interiors | 6901.54 |
| 2026-10 | Kauri Kitchens | 6826.35 |
| 2026-10 | Fir Furniture | 6781.32 |
| 2026-11 | Hazel Hotels | 6877.31 |
| 2026-11 | Alder Bakery | 6750.98 |
| 2026-11 | Cedar Cycles | 5863.47 |

A customer outside a month's top three has no bar that month, and the line under the chart
counts those gaps. Hovering a bar shows each customer's part and the month's total. The PNG is in
the light theme's colours on white, whatever the app's theme.

## Variations

- **Without the block:** run the query with no `[chart]` lines, click **Chart** above the result,
  and pick **Bars**, X `month`, Y `net` and the series `customer` in its toolbar. **Save to
  query** writes the block above the statement for you.
- **Side by side:** leave out `stack = true` for a bar per customer, next to each other.
- **Every month in a report:** the same `[chart]` keys work in a report's `[[chart]]`, which
  writes the picture each time the report runs (see
  [Charts](../reports.md#charts) in Reports).
- **SQLite:** on **shop**, `strftime('%Y-%m', l.ordered_on)` takes the place of `to_char`, and
  the customers' names come from **crm** in MongoDB, so a report joins them (see the
  `order-history` [example report](../reports.md#the-examples)).

## See also

- [Charts](../charts.md): the five kinds, series, stacking, and every key.
- [A chart in the query](../charts.md#a-chart-in-the-query)

*Walked through with DbRover 0.41 on 2026-11-28, on the sample shop.*
