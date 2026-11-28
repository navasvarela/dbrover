-- The cookbook's "A query you run with new values": one customer's orders in a period, with
-- what each came to, for whoever asks next. Save it once; each run asks for the values.
-- DbRover's tests run it with the recipe's values (cust-03, October 2026) and compare its rows
-- with examples/cookbook/expected/customer-orders.csv.

-- ANCHOR: query
-- One customer's orders from :since, up to but not including :until.
SELECT l.order_no,
       min(l.ordered_on) AS ordered_on,
       count(*) AS lines,
       sum(l.amount) AS total
FROM shop.order_lines l
WHERE l.customer_id = :customer
  AND l.ordered_on >= :since
  AND l.ordered_on < :until
GROUP BY l.order_no
ORDER BY ordered_on, l.order_no;
-- ANCHOR_END: query
