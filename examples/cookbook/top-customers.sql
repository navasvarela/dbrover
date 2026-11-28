-- The cookbook's "From a question to a chart": who are the shop's best customers, month by
-- month? Each month's three customers with the most net sales, on shop-postgres, as stacked
-- bars. DbRover's tests run this query and compare its rows with
-- examples/cookbook/expected/top-customers.csv.

-- ANCHOR: query
-- The three customers with the most net sales in each month, returns taken off.
-- [chart]
-- kind = "bars"
-- stack = true
-- x = "month"
-- y = "net"
-- series = "customer"
-- title = "Top customers by month"
WITH monthly AS (
  SELECT to_char(l.ordered_on, 'YYYY-MM') AS month,
         c.name AS customer,
         sum(l.amount) AS net
  FROM shop.order_lines l
  JOIN shop.customers c ON c.id = l.customer_id
  GROUP BY month, customer
),
ranked AS (
  SELECT month, customer, net,
         rank() OVER (PARTITION BY month ORDER BY net DESC) AS place
  FROM monthly
)
SELECT month, customer, net
FROM ranked
WHERE place <= 3
ORDER BY month, net DESC;
-- ANCHOR_END: query
