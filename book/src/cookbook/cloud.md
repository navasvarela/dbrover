# Cloud

Recipes for databases and files that live with a cloud provider. Each one says under its title
what it was tried on. Where the repository has a local stand-in for the service, the recipe ran
on it; where it doesn't, it says so, and its last section lists what to check first on the real
service.

- [Amazon RDS and Aurora with IAM sign-in](rds-iam.md): no database password at all.
- [Query Parquet files in S3](parquet-in-s3.md): a bucket's files as tables, read where they lie.
- [BigQuery without a surprise bill](bigquery-cost.md): a byte limit, and a login that may only
  read.
- [Snowflake and Databricks without a surprise bill](warehouses.md): a time limit, a small
  warehouse and a read-only role.
