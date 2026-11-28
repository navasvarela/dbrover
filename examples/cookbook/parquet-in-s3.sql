-- The cookbook's "Query Parquet files in S3": the shop's archived order lines, Parquet files in
-- a folder per month in the bucket, read in place by a DuckDB data source on the bucket ("lake"
-- in the cookbook's settings). DbRover's tests run the query on the MinIO test server and
-- compare its rows with examples/cookbook/expected/parquet-in-s3.csv.

-- ANCHOR: query
-- Each archived month's order lines and net sales. hive_partitioning makes each folder's
-- month=… a column, and a WHERE on it skips the other months' files unread.
SELECT month, count(*) AS lines, sum(amount) AS net
FROM read_parquet('s3://dbrover/shop/archive/*/*.parquet', hive_partitioning = true)
GROUP BY month
ORDER BY month;
-- ANCHOR_END: query
