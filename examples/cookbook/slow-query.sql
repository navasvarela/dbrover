-- The cookbook's "Make a slow query fast from its plan": what a customer looked at on one day,
-- from 200,000 page views, before and after an index. DbRover's tests read the query's plan
-- before and after the index.

-- ANCHOR: query
-- What cust-07 looked at on 14 October.
SELECT visited_at, path
FROM shop.visits
WHERE customer_id = 'cust-07'
  AND visited_at >= '2026-10-14'
  AND visited_at < '2026-10-15'
ORDER BY visited_at;
-- ANCHOR_END: query

-- ANCHOR: index
-- The customer first, since the query asks for one customer; then the time, so the index
-- finds that customer's views of the one day without reading the others.
CREATE INDEX visits_customer_time ON shop.visits (customer_id, visited_at);
-- ANCHOR_END: index
