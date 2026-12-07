# Amazon Web Services

## Amazon RDS and Aurora

Choose **Amazon RDS or Aurora PostgreSQL** or **… MySQL** in **New data source › Amazon Web
Services** ([adding one](cloud-services.md#adding-one)). The host is the instance's endpoint, or
for Aurora the cluster's writer or reader endpoint, all ending in `.rds.amazonaws.com`.

The cookbook's [Amazon RDS and Aurora with IAM sign-in](cookbook/rds-iam.md) walks through
this sign-in from the AWS side to a first query.

- **TLS** is `require`. RDS signs its certificates with its own authority: to check them, download
  AWS's `global-bundle.pem` (from the RDS documentation's "Using SSL/TLS" page), set **TLS** to
  `verify-full` and choose it as the **CA file**.
- **Sign in with** is a password, or **AWS IAM** with a profile and region, as described in
  [Cloud sign-in](cloud.md#aws-iam). IAM sign-in must be turned on for the instance, and the
  user granted it.

RDS and Aurora behave as their engines do; DbRover changes nothing else for them.

## Amazon Redshift

Choose **Amazon Redshift**, for a provisioned cluster or a Serverless workgroup. The host ends
in `.redshift.amazonaws.com` or `.redshift-serverless.amazonaws.com`, the port is 5439, and
every cluster starts with the database `dev`.

Redshift speaks PostgreSQL's protocol, so it is a PostgreSQL data source, but its catalog is
its own. DbRover sees from the server's version that it is Redshift, shows **Amazon Redshift**
as the server, and browses it through Redshift's own system views.

### Signing in with AWS IAM

**Sign in with** is a database user's password (or a
[password command](data-sources.md#password-from-a-command) that prints one), or **AWS IAM**
with a profile and region, as in [Cloud sign-in](cloud.md#aws-iam). With AWS IAM, DbRover asks
Redshift's own credentials API for a user and a password on every connection. They last 15
minutes, and the connection opened with them stays open after that. Nothing is kept.

| Field | Default | Notes |
| --- | --- | --- |
| Redshift | from the host | **Provisioned** or **Serverless**. |
| Cluster or Workgroup | the host's | Read from a host such as `examplecluster.abc123xyz.eu-west-1.redshift.amazonaws.com`. Name it here when the host doesn't, as through an [SSH tunnel](data-sources.md#ssh-tunnels), a private endpoint or a custom domain. |
| Region | the host's | Read from the host too, else the profile's. |
| Sign in as | IAM identity | On a provisioned cluster: **IAM identity** (`GetClusterCredentialsWithIAM`) signs in as the database user Redshift keeps for your IAM user or role; **Database user** (`GetClusterCredentials`) signs in as the data source's **User**, for clusters whose grants are on database users and groups. Serverless signs in only as the IAM identity (`GetCredentials`). |
| Groups | none | For a database user: the groups it joins for the connection, comma-separated. |
| Create the user | off | For a database user: Redshift creates it if it doesn't exist. |
| Connect through | the network | **The network** is PostgreSQL's protocol to the host and port. **The Data API** sends each statement through the Redshift Data API over AWS's HTTPS, for a cluster in a private network: no route to the cluster, TLS mode or tunnel is needed. |

The profile needs `redshift:GetClusterCredentialsWithIAM`, `redshift:GetClusterCredentials` or
`redshift-serverless:GetCredentials` for the sign-in it uses, and `redshift-data:*` to go
through the Data API. In `data_sources.toml`, what the host doesn't say is written in the
sign-in:

```toml
cloud_sign_in = { provider = "aws", profile = "analytics", redshift = { cluster = "examplecluster", user = "database-user", groups = ["readers"], connect_through = "data-api" } }
```

Through the Data API, a console keeps one Data API session, so `SET`, temporary tables and
transactions last from one statement to the next, as they do over the network. A session ends
an hour after its last statement; the console's next statement then says the connection was
lost, and [**Reconnect**](consoles.md#when-the-connection-is-lost) starts a new session.
Statements aren't checked as you type, since each check would be a statement Redshift runs.

### The explorer

- The databases, each one's schemas, then their **tables** (external tables from Redshift
  Spectrum marked *external*), **views**, **materialized views** (marked *stale* where
  `SVV_MV_INFO` says so), **functions** and **procedures**, named with their argument types.
- A column's detail is its type, encoding, place in the distribution and sort keys, and comment
  (`integer, not null, encode az64, sort key 1`), from `SVV_REDSHIFT_COLUMNS`.
- A table's detail is its distribution style, sort key, rows and size, from `SVV_TABLE_INFO`:
  `distribution KEY(customer_id), sort key (created_at, id), 1234 rows, 12 MB`. That view
  lists only tables with rows, and only to superusers and the users granted it. A table it
  doesn't list says so instead of showing rows and size.
- **Show definition** on an object of the connected database shows what `SHOW TABLE`,
  `SHOW VIEW` (for a view or a materialized view) or `SHOW PROCEDURE` answers. An external
  table and a function have none.
- Typing in the explorer's filter [searches the server](cloud.md#searching-a-large-catalog)
  through `svv_all_tables`.

### What a statement costs

Redshift Serverless bills each statement's compute by the second, a minute at least. A
provisioned cluster bills its nodes by the hour, whatever runs. **Stop statements after** is
sent as `statement_timeout` when each connection opens (a Data API session's first
statement), so Redshift itself stops a statement that runs longer, and the console says which
limit stopped it. A new Serverless data source starts at 10 minutes, and a provisioned one
with no limit; empty is none. A console's own `SET statement_timeout` changes it for that
console. Nothing estimates a statement before it runs: Redshift's `EXPLAIN` gives cost units,
not time or money. It is kept as `stop_after_seconds = 600`, beside the server's settings.

### AI assistants

[`dbrover mcp`](mcp.md) runs an assistant's reads in a read-only transaction, and its changes
only as far as its project's [permissions](mcp.md#permissions) allow, as on PostgreSQL. A Redshift
data source signed in with AWS IAM has an **MCP profile** instead of an MCP login: another AWS
profile for assistants to sign in as, which Redshift gives a database user of its own, so they
get only that identity's grants.

### What stays as it is

- **Editing rows**: a table's data opens read-only. Redshift doesn't enforce its primary and
  unique keys, so an edit by one could change several rows.
- **The object helpers** (New table, Modify table and the rest), which write PostgreSQL's DDL,
  aren't offered, nor Redshift's own `DISTKEY`, `SORTKEY` and `ENCODE`: write Redshift's DDL in
  a console.
- A report reads Redshift's rows as text, with no `UNLOAD` to a bucket.

## DynamoDB, Athena and S3

The same **Amazon Web Services** menu has [DynamoDB](dynamodb.md) and
[Amazon Athena](athena-trino.md), which sign in with the same AWS profiles. Files in an S3
bucket are read by a DuckDB data source: see [Object storage and MotherDuck](object-storage.md).

## Not tried against AWS yet

Built and tested without an AWS account: AWS's calls against exchanges written from its API
references, Redshift's catalog against views imitating its system views in PostgreSQL. To try
by hand:

- an RDS PostgreSQL and an RDS MySQL instance with a password and with AWS IAM (TLS `require`,
  then `verify-full` with the bundle), and an Aurora cluster's reader endpoint;
- a Redshift cluster and a Serverless workgroup, browsed down to a table's columns and keys, an
  external table, a materialized view, a procedure, **Show definition** and a search;
- Redshift signed in with AWS IAM as the IAM identity (the user name a role gets), as a database
  user with groups, and on Serverless, each over the network and through the Data API;
- a statement stopped by **Stop statements after**, and the words Redshift says it with;
- dates, timestamps, `DECIMAL` and `SUPER` values through the Data API, and a console whose Data
  API session has ended.
