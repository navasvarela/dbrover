-- The cookbook's "Check a migration before it reaches production": the shop's next version,
-- as a release would leave it, in a schema of its own beside `shop` on shop-postgres. Its
-- tables are empty: schema compare reads only their definitions.
--
-- Run it all in a console on shop-postgres. It replaces the schema `shop_next`.

-- ANCHOR: next
DROP SCHEMA IF EXISTS shop_next CASCADE;
CREATE SCHEMA shop_next;

-- The release changes three things: prices may reach 100 million, customers get an email
-- address, and a customer's visits are found by an index rather than by reading them all.
CREATE TABLE shop_next.products (
  id       integer PRIMARY KEY,
  sku      text NOT NULL UNIQUE,
  name     text NOT NULL,
  category text NOT NULL,
  price    numeric(12,2) NOT NULL
);

CREATE TABLE shop_next.customers (
  id      text PRIMARY KEY,
  name    text NOT NULL,
  city    text,
  country text,
  email   text
);

CREATE TABLE shop_next.order_lines (
  id          integer PRIMARY KEY,
  order_no    integer NOT NULL,
  product_id  integer NOT NULL REFERENCES shop_next.products (id),
  ordered_on  date NOT NULL,
  customer_id text NOT NULL REFERENCES shop_next.customers (id),
  quantity    integer NOT NULL,
  amount      numeric(10,2) NOT NULL
);

CREATE TABLE shop_next.visits (
  id          integer PRIMARY KEY,
  visited_at  timestamp NOT NULL,
  customer_id text REFERENCES shop_next.customers (id),
  path        text NOT NULL
);

CREATE INDEX visits_customer_id ON shop_next.visits (customer_id);
-- ANCHOR_END: next
