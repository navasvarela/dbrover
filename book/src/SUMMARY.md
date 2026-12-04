# Summary

[Introduction](introduction.md)

# Getting started

- [Install and first launch](install.md)
- [Your first query](first-query.md)
- [How DbRover fits together](concepts.md)

# Cookbook

- [The cookbook](cookbook/README.md)
- [The sample shop](cookbook/shop.md)
- [Configuration](cookbook/configuration.md)
  - [Reach a database through an SSH tunnel](cookbook/ssh-tunnel.md)
  - [Keep a password in your password manager](cookbook/password-command.md)
  - [Make production hard to change by accident](cookbook/careful-production.md)
  - [Give a teammate your data sources, without your passwords](cookbook/share-data-sources.md)
- [Querying](cookbook/querying.md)
  - [From a question to a chart](cookbook/question-to-chart.md)
  - [A query you run with new values](cookbook/parameterised-query.md)
  - [Make a slow query fast from its plan](cookbook/slow-query.md)
  - [Find where a value lives](cookbook/find-a-value.md)
- [Working with data](cookbook/data.md)
  - [Load a spreadsheet into a table](cookbook/import-csv.md)
  - [Fix a few rows by hand, and undo it](cookbook/edit-rows.md)
- [Reports](cookbook/reports.md)
  - [Last month's sales in Excel, every month](cookbook/monthly-sales.md)
  - [This year's sales, half of them archived in S3](cookbook/archive-in-s3.md)
  - [Test a report before it ships](cookbook/test-a-report.md)
- [Cloud](cookbook/cloud.md)
  - [Amazon RDS and Aurora with IAM sign-in](cookbook/rds-iam.md)
  - [Query Parquet files in S3](cookbook/parquet-in-s3.md)
  - [BigQuery without a surprise bill](cookbook/bigquery-cost.md)
  - [Snowflake and Databricks without a surprise bill](cookbook/warehouses.md)
- [Operations](cookbook/operations.md)
  - [Last night's dump, restored into a scratch database](cookbook/nightly-dump.md)
  - [Find the session that blocks everyone, and stop it](cookbook/blocking-session.md)
  - [Check a migration before it reaches production](cookbook/check-a-migration.md)

# Data sources

- [Data sources](data-sources.md)
- [Cloud sign-in and costs](cloud.md)
- [Managed databases in the cloud](cloud-services.md)
  - [Amazon Web Services](aws.md)
  - [Google Cloud](google-cloud.md)
  - [Microsoft Azure](azure.md)
  - [Neon](neon.md)
  - [Supabase](supabase.md)
  - [ClickHouse Cloud](clickhouse-cloud.md)
- [Object storage and MotherDuck](object-storage.md)
- [DynamoDB](dynamodb.md)
- [Athena and Trino](athena-trino.md)
- [BigQuery](bigquery.md)
- [Snowflake](snowflake.md)
- [Databricks](databricks.md)
- [Moving data sources to another machine](sharing.md)

# Browsing and changing databases

- [The explorer](explorer.md)
- [Creating and changing tables](objects.md)
- [Views and schemas](views-schemas.md)
- [Users and roles](users-roles.md)
- [Server activity](server-activity.md)
- [Searching data](data-search.md)
- [Dump and restore](dump-restore.md)
- [ER diagrams](diagrams.md)
- [Comparing schemas](schema-compare.md)

# Querying

- [Query consoles](consoles.md)
- [Charts](charts.md)
- [Files, parameters and find](files-parameters.md)
- [Reading query plans](explain-plans.md)
- [The query history](history.md)

# Working with data

- [Working with table data](table-data.md)
- [Exporting and copying rows](exporting.md)
- [Your own export formats](export-formats.md)

# Reports

- [Reports](reports.md)

# Customising and extending

- [Settings](settings.md)
- [Actions, snippets and themes](customising.md)
- [Connecting an AI assistant](mcp.md)

# Reference

- [Keyboard shortcuts](shortcuts.md)
- [Where DbRover keeps its files](files.md)
- [Troubleshooting](troubleshooting.md)
- [Words this manual uses](glossary.md)
