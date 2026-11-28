# Reports

Recipes for the files someone asks for again and again:

- [Last month's sales in Excel, every month](monthly-sales.md): a report run by cron, with no
  one at the keyboard.
- [This year's sales, half of them archived in S3](archive-in-s3.md): one report over a
  database and Parquet files in a bucket.
- [Test a report before it ships](test-a-report.md): a CI job that runs each report on a fixture
  and compares what it writes.
