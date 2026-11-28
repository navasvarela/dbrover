-- The bike shop's order lines from January to August 2026, archived as Parquet, for the
-- cookbook's "This year's sales, half of them archived in S3": the months before the 720 lines
-- that examples/reports/shop.sql and shop-postgres.sql hold. Every value comes from a formula
-- in the same style as theirs; none of it is anyone's real data.
--
-- The files are checked in under docker/minio/dbrover/shop/archive/, which the minio service
-- serves as s3://dbrover/shop/archive/. To make them again, run this script in DuckDB 1.5 from
-- docker/minio/dbrover/shop/ (`duckdb < ../../../../examples/cookbook/archive.sql`): it replaces the
-- folder. A change to the files is a change to the cookbook's expected results.

CREATE TEMP TABLE products (id INTEGER, category VARCHAR, price DECIMAL(10,2));
INSERT INTO products VALUES
  (1, 'bikes', 649), (2, 'bikes', 1290), (3, 'parts', 24), (4, 'parts', 18),
  (5, 'clothing', 89), (6, 'clothing', 29), (7, 'accessories', 39), (8, 'accessories', 12);

-- 1,944 lines over 243 days, eight a day, two to an order. Every tenth line returns what the
-- line before it sold. `//` is DuckDB's integer division.
COPY (
  WITH lines AS (
    SELECT i,
           CASE WHEN i % 10 = 0 THEN i - 1 ELSE i END AS line,
           CASE WHEN i % 10 = 0 THEN -1 ELSE 1 END AS sign
    FROM range(1, 1945) AS t(i)
  ),
  priced AS (
    SELECT l.*, p.id AS product_id, p.price,
           l.sign * CASE p.category WHEN 'bikes' THEN 1 ELSE 1 + l.line % 4 END AS quantity
    FROM lines l
    JOIN products p ON p.id = (l.line * 5) % 7 + 1
  )
  SELECT CAST(i AS INTEGER) AS id,
         CAST((line + 1) // 2 AS INTEGER) AS order_no,
         product_id,
         CAST(DATE '2026-01-01' + CAST((i - 1) // 8 AS INTEGER) AS DATE) AS ordered_on,
         'cust-' || lpad(CAST(((line + 1) // 2) % 12 + 1 AS VARCHAR), 2, '0') AS customer_id,
         CAST(quantity AS INTEGER) AS quantity,
         CAST(quantity * (price + ((line * 31) % 100) / 100) AS DECIMAL(10,2)) AS amount,
         strftime(DATE '2026-01-01' + CAST((i - 1) // 8 AS INTEGER), '%Y-%m') AS month
  FROM priced
  ORDER BY i
) TO 'archive' (FORMAT parquet, PARTITION_BY (month), OVERWRITE_OR_IGNORE,
                FILENAME_PATTERN 'part-{i}');
