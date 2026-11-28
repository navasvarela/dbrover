-- The made-up bike shop of examples/reports/shop.sql, on PostgreSQL, for the cookbook in the
-- manual: the same eight products and 720 order lines, row for row, the twelve customers of
-- examples/reports/shop-customers.js, and 200,000 page views for the slow-query recipe. Every
-- value comes from a formula, so the shop is the same on every machine; none of it is anyone's
-- real data.
--
-- Make it in DbRover: open this file in the console of a PostgreSQL data source (File → Open…)
-- and run it all. It replaces the schema "shop". `just shop` runs it on the test server.

DROP SCHEMA IF EXISTS shop CASCADE;
CREATE SCHEMA shop;

CREATE TABLE shop.products (
  id       integer PRIMARY KEY,
  sku      text NOT NULL UNIQUE,
  name     text NOT NULL,
  -- accessories, bikes, clothing or parts
  category text NOT NULL,
  price    numeric(10,2) NOT NULL
);

-- The bell is never ordered, so a report that lists every product shows one without sales.
INSERT INTO shop.products (id, sku, name, category, price) VALUES
  (1, 'B-100', 'City bike', 'bikes', 649),
  (2, 'B-200', 'Road bike', 'bikes', 1290),
  (3, 'P-100', 'Chain', 'parts', 24),
  (4, 'P-200', 'Brake pads', 'parts', 18),
  (5, 'C-100', 'Rain jacket', 'clothing', 89),
  (6, 'C-200', 'Gloves', 'clothing', 29),
  (7, 'A-100', 'Lights', 'accessories', 39),
  (8, 'A-200', 'Bell', 'accessories', 12);

-- Two have no country.
CREATE TABLE shop.customers (
  id      text PRIMARY KEY,
  name    text NOT NULL,
  city    text,
  country text
);

INSERT INTO shop.customers (id, name, city, country) VALUES
  ('cust-01', 'Alder Bakery', 'Lyon', 'FR'),
  ('cust-02', 'Birch Books', 'Porto', 'PT'),
  ('cust-03', 'Cedar Cycles', 'Ghent', 'BE'),
  ('cust-04', 'Dogwood Design', 'Leeds', 'GB'),
  ('cust-05', 'Elm Electrics', 'Bilbao', 'ES'),
  ('cust-06', 'Fir Furniture', 'Turin', 'IT'),
  ('cust-07', 'Gum Garden Centre', 'Cork', NULL),
  ('cust-08', 'Hazel Hotels', 'Graz', 'AT'),
  ('cust-09', 'Ivy Interiors', 'Malmö', 'SE'),
  ('cust-10', 'Juniper Joinery', 'Aarhus', 'DK'),
  ('cust-11', 'Kauri Kitchens', 'Utrecht', 'NL'),
  ('cust-12', 'Larch Lighting', NULL, NULL);

-- A return is a line of its own, with a negative quantity and amount.
CREATE TABLE shop.order_lines (
  id          integer PRIMARY KEY,
  order_no    integer NOT NULL,
  product_id  integer NOT NULL REFERENCES shop.products (id),
  ordered_on  date NOT NULL,
  customer_id text NOT NULL REFERENCES shop.customers (id),
  quantity    integer NOT NULL,
  amount      numeric(10,2) NOT NULL
);

-- 720 lines over 91 days, two to an order, from twelve customers. A bike sells one at a time,
-- anything else one to four at a time, at its price plus a few cents that vary by line. Every
-- tenth line returns what the line before it sold. The arithmetic is shop.sql's, integer
-- division included, so both shops hold the same rows.
INSERT INTO shop.order_lines (id, order_no, product_id, ordered_on, customer_id, quantity, amount)
WITH lines AS (
  SELECT i,
         CASE WHEN i % 10 = 0 THEN i - 1 ELSE i END AS line,
         CASE WHEN i % 10 = 0 THEN -1 ELSE 1 END AS sign
  FROM generate_series(1, 720) AS i
),
priced AS (
  SELECT l.*, p.id AS product_id, p.price,
         l.sign * CASE p.category WHEN 'bikes' THEN 1 ELSE 1 + l.line % 4 END AS quantity
  FROM lines l
  JOIN shop.products p ON p.id = (l.line * 5) % 7 + 1
)
SELECT i,
       (line + 1) / 2,
       product_id,
       date '2026-09-01' + (i - 1) * 91 / 720,
       'cust-' || lpad((((line + 1) / 2) % 12 + 1)::text, 2, '0'),
       quantity,
       quantity * (price + ((line * 31) % 100) / 100.0)
FROM priced
ORDER BY i;

-- 200,000 page views over the same 91 days, one every 39 seconds or so: a third of them by
-- visitors who haven't signed in, so with no customer. No index but the key, so looking up one
-- customer's views reads the whole table, until the slow-query recipe adds one.
CREATE TABLE shop.visits (
  id          integer PRIMARY KEY,
  visited_at  timestamp NOT NULL,
  customer_id text REFERENCES shop.customers (id),
  path        text NOT NULL
);

INSERT INTO shop.visits (id, visited_at, customer_id, path)
SELECT i,
       timestamp '2026-09-01' + ((i - 1) * 39.312) * interval '1 second',
       CASE WHEN i % 3 = 0 THEN NULL ELSE 'cust-' || lpad((((i / 3) * 5) % 12 + 1)::text, 2, '0') END,
       '/products/' || p.sku
FROM generate_series(1, 200000) AS i
JOIN shop.products p ON p.id = (i * 13) % 8 + 1;

-- Fresh statistics, so the planner's choices are the same on every machine.
ANALYZE shop.products, shop.customers, shop.order_lines, shop.visits;
