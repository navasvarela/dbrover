# Cloud and big data

Status: **C0 built** (2026-11-02); **C1 built** (2026-11-03), tried only against local
stand-ins; **C2 built** (2026-11-04), tried only against local stand-ins; **C3 built**
(2026-11-05), Athena tried only against exchanges written from its documentation and Trino
against its container; **C4 built** (2026-11-08), BigQuery tried only against exchanges
written from its documentation and the community emulator; **C5 built** (2026-11-23),
Snowflake tried only against exchanges written from its documentation; **C6 built**
(2026-11-24), Databricks tried only against exchanges written from its documentation; **C7
chosen** (2026-11-29), Redshift, planned and not built. Proposed on
2026-10-27; the order and the decisions below are confirmed as each milestone starts. The
providers' priority was set on 2026-10-28: AWS, then Google Cloud, then Azure. On 2026-11-01
DynamoDB was moved ahead of the track, as the NoSQL track's [N5](nosql.md#n5--dynamodb), with
the two parts of C0 it needs: the AWS sign-in and a cost guard against reading a whole table.

DbRover connects to databases you run or reach by host and port. Much of the data people query
today lives elsewhere: managed databases signed into with a cloud account instead of a password,
Parquet and table formats in object storage, and warehouses such as Snowflake and BigQuery that
answer over HTTPS and bill by the work a query does. This plan brings those in, starting with
what costs least: the engines DbRover already speaks, hosted in the cloud.

## What changes when the data is in the cloud

Each warehouse is a new engine, built like any other (see [Adding a database](adding-a-database.md)).
What is new is shared by all of them, and is built once:

- **Signing in with a cloud account.** Managed databases accept short-lived tokens from AWS IAM,
  Google Cloud IAM or Microsoft Entra ID instead of a stored password, and warehouses accept
  only tokens, key pairs or OAuth. DbRover should reuse the sign-in the user already has, never
  store a cloud secret itself, and refresh tokens before they expire.
- **Queries that cost money.** BigQuery bills by bytes scanned, Snowflake and Databricks by
  warehouse time, Athena by bytes scanned. Things DbRover does without asking on a local
  database (counting a table's rows, **Open data**, completion's catalog reads, W5's
  **Export every row**) can cost real money there. The user needs to see the cost before
  running, a limit per data source, and defaults that never scan a whole table unasked.
- **Queries that run as jobs.** Warehouses run a statement as a job: submit, poll, page through
  the results, cancel by the job's id. The engine's cursor and cancel model needs that shape,
  including results that arrive in many partitions.
- **Catalogs too large to load at once.** A BigQuery organisation or a Unity Catalog can have
  thousands of projects, datasets or schemas. The explorer must load lazily, page, and search on
  the server instead of walking everything.
- **No container to test against.** Snowflake, BigQuery and Databricks have no official local
  server, so CI can't run the conformance suite against them the way it does for the engines in
  `docker-compose.yml`.

## Which services, and in what order

The providers come in this order: **AWS, then Google Cloud, then Azure.** Within each milestone,
AWS's services are built and tried first, Google Cloud's next and Azure's last, and a warehouse
that belongs to one of them comes before the ones that run on any cloud. Services that aren't
tied to a provider (Neon, Supabase, ClickHouse Cloud, MotherDuck, Snowflake, Databricks) aren't
ranked by it.

1. **Managed versions of the engines DbRover already has.** They need no new protocol, only
   cloud sign-in and fixes for what each catalog does differently. The cheapest step, and it
   reaches the most users.
   - AWS: Amazon RDS and Aurora (PostgreSQL and MySQL), and Amazon Redshift, which speaks
     PostgreSQL's protocol with its own catalog.
   - Google Cloud: Cloud SQL for PostgreSQL, MySQL and SQL Server.
   - Azure: Azure Database for PostgreSQL and MySQL, Azure SQL, and Azure's warehouses that
     speak SQL Server's protocol: Synapse's dedicated and serverless SQL pools, and Microsoft
     Fabric's warehouse and SQL analytics endpoint.
   - Not tied to a provider: Neon, Supabase and ClickHouse Cloud.
2. **Object storage through DuckDB.** DuckDB, already compiled into DbRover, reads Parquet, CSV
   and JSON from S3, Google Cloud Storage and Azure Blob Storage, in that order, and Iceberg and
   Delta tables, through its own extensions. That is a data lake console with no new driver,
   plus MotherDuck (hosted DuckDB) through the same engine.
3. **Athena and Trino.** Athena is AWS's own query service and needs only C0's AWS sign-in;
   it speaks Trino's dialect through AWS's API, with results written to S3. Trino's HTTP
   protocol (submit, then follow `nextUri`) then covers Trino, Starburst and Presto with the same
   dialect.
4. **BigQuery.** Google's warehouse, with a REST jobs API, GoogleSQL, and a dry run that says
   how many bytes a query will scan before it runs.
5. **Snowflake.** The most used cloud warehouse among the tools DbRover is compared with, and
   available on all three clouds. Its SQL API is HTTPS with JSON results (Arrow is only in its
   connectors' private protocol; see [C5](#rows-and-columnar-batches-in-c5)), which fits the
   BigQuery driver's shape.
6. **Databricks SQL.** A SQL warehouse over Unity Catalog's three-level names, through the
   Statement Execution API (HTTPS, like Snowflake's), also on all three clouds, with Arrow
   results through its external links (see [C6](#rows-and-columnar-batches-in-c6)).

Azure's warehouses don't need a milestone of their own: Synapse and Fabric answer over SQL
Server's protocol, so they come in C1 through the SQL Server driver, with Fabric signing in only
with Entra ID. The order between Snowflake and Databricks is a proposal; it is checked against
current usage numbers, as [More databases](databases.md) did for its engines, when the track
starts.

Left out on purpose:

- **Hadoop-era engines** (Hive through Thrift, Impala, Spark Thrift Server). Fewer new users,
  Thrift and SASL protocols, and the same data usually reachable through Trino or Databricks.
- **NoSQL cloud stores** (Cosmos DB, Bigtable, Firestore), for now. The
  [NoSQL track](nosql.md) builds what they need first: query languages beside SQL and
  document results. DynamoDB, the first of them, is that track's N5, built ahead of C0 with
  C0's AWS sign-in and its own cost guard; Cosmos DB's MongoDB API may already connect through
  that track's MongoDB driver.
- **Running or managing cloud resources** (creating instances, scaling warehouses, IAM policy).
  DbRover queries data; the cloud consoles and infrastructure-as-code tools manage it.

## Milestones

### C0 — Cloud sign-in, cost guards and jobs

The groundwork every later milestone needs. Started on 2026-11-02, right after W8, with AWS's
sign-in and DynamoDB's cost guard already built by [N5](nosql.md#n5--dynamodb); C0 builds the
rest on them rather than beside them.

- **Credential providers** in the `dbrover-cloud` crate, chosen per data source, built in the
  providers' order:
  - AWS: the default credential chain of AWS's own SDK, `aws-config`, with a profile and a
    region per data source, for AWS's APIs, built first for DynamoDB in N5 as the crate's
    `aws` module; then, from the same chain, an IAM authentication token for RDS and Aurora
    (PostgreSQL and MySQL);
  - Google Cloud: an access token from Application Default Credentials, for Cloud SQL's IAM
    database authentication;
  - Microsoft Entra ID: an access token for Azure SQL, Synapse, Fabric and Azure Database for
    PostgreSQL and MySQL, which also completes SQL Server's planned Entra ID sign-in (see
    [More databases](databases.md#decisions)).
  Tokens are fetched when connecting and refreshed before they expire; none is stored,
  logged or written to the history.
- **Cost guards**, as a per-data-source setting next to the safety level (W2): a limit (bytes
  scanned, or a time budget) above which a statement asks first, and quiet defaults for the
  explorer and the grid, so that no automatic action scans a whole table. DynamoDB's is the
  first (N5): the data source's `CostGuard` asks before a statement reads a whole table, and
  bounds what each page reads; C0 adds the limits beside it.
- **Jobs in the engine:** a cursor that submits, polls and pages, with cancel by job id, and a
  status line showing what the job has done so far (bytes, rows, elapsed time). ClickHouse's
  `query_id` cancel is the first user.
- **Lazy, searchable catalogs** in the explorer, for catalogs with thousands of children.

#### What N5 already built

- `dbrover-cloud::aws`: `AwsSignIn` (default chain, a profile alone, or a local emulator's
  made-up keys), on rustls with ring, with a test that no AWS crate brings aws-lc-rs.
- `CostGuard` on `DynamoDbConfig` (`cost_guard = "off"` turns it off), read through
  `ConnectionConfig::cost_guard`; `Connection::full_scan` and `FullScan`; the engine's
  `session/cost.rs`, `Event::ScanHeld` and `ScanApproval`; the console's **Scan anyway**; Run
  to file and the MCP server refusing.
- Paging and the server's filter in the explorer came earlier still, with
  [N0a·4](nosql.md#n0a--groundwork-languages-safety-and-the-explorer): every level loads when it
  is expanded, a large one a thousand nodes at a time, and the filter box asks the server again
  for a partial level.

#### Layers

Each layer is one pull request in a stack, useful and tested on its own, with no cloud account:
providers are tried with local fakes (a token endpoint on `127.0.0.1`, a program standing in for
a CLI) and with tokens the tests make up. None reads the machine's own sign-in.

- **C0a — Plan:** this section, C0's rows in [Decisions](#decisions) and [Risks](#risks), and
  the roadmap's entry in layers.
- **C0b — Google Cloud sign-in** (built): a provider-neutral `AccessToken` (the secret, which never
  prints, and when it expires) and a cache that fetches a new one when less than five minutes
  are left, shared by every provider. A `google` module signs in with Application Default
  Credentials as Google's own libraries find them: the file `GOOGLE_APPLICATION_CREDENTIALS`
  names, else the one `gcloud auth application-default login` writes. Its two common kinds are
  read by DbRover: a user's refresh token (`authorized_user`) and a service account's key
  (`service_account`, a JWT signed with RS256 by ring). The other kinds (workload identity
  federation, impersonation) and the metadata server of a Google Cloud VM are refused with
  their names, and wait for someone to need them. Requests go over hyper and rustls with ring,
  as the Elasticsearch driver's do.
  **Exit:** both kinds of file get a token from a fake token endpoint, signed and asked for as
  Google documents; a token is reused until five minutes before it expires; an unknown kind
  and a missing file are errors naming what to do.
- **C0c — Microsoft Entra ID sign-in** (built): an `entra` module that asks the sign-in of the Azure
  CLI (`az account get-access-token`) or of the Azure Developer CLI (`azd auth token`) for a
  token, with the program and its arguments as a list (no shell), an optional tenant, a
  timeout, and the resource a database expects (Azure SQL's or Azure Database's). The token
  and its expiry come from the program's JSON. Managed identity, a service principal's secret
  and a browser sign-in come later, when someone needs them.
  **Exit:** a stand-in program's JSON becomes a token with the right expiry, for each CLI; a
  program that isn't installed, fails, says nothing or runs past the timeout is an error that
  says which, with its standard error.
- **C0d — Signing in to a database with a cloud account** (built): the password of a PostgreSQL,
  MySQL or SQL Server data source can come from a cloud sign-in instead of the keychain or a command
  (W9), chosen in the dialog's **Password** section as **AWS IAM**, **Google Cloud** or **Microsoft
  Entra ID**:
  - AWS: an RDS IAM authentication token, made on the machine from the profile's credentials
    with AWS's own signer (`aws-sigv4`, already in the build for N5) for the data source's
    host, port, user and region; nothing is sent to AWS to make it.
  - Google Cloud: the ADC token, as the password of Cloud SQL's IAM users. It is asked for with
    the `sqlservice.login` scope alone, since the database server gets to see it, and cached
    apart from the token for Google's APIs.
  - Entra ID: the CLI's token, as the password on PostgreSQL and MySQL, and through TDS's own
    token sign-in (`tiberius`'s `AuthMethod::AADToken`) on SQL Server.
  The token is fetched on every connection, as W9's command is run, so reconnecting and each
  new console sign in afresh; it is never written to the keychain, a file, the log or the
  history. A data source has either a password command or a cloud sign-in, never both. A cloud
  sign-in needs TLS that can't fall back to plain text (**require** or **verify-full**, and on
  SQL Server **prefer**, which never does), checked before a token is asked for. A server on the
  same computer is let off, for the Cloud SQL Auth Proxy, which takes plain text there; not on
  MySQL, whose IAM users sign in with the `mysql_clear_password` plugin.
  **Exit:** an RDS token for fixed credentials and a fixed time matches the one AWS's own
  signer makes, with `X-Amz-Expires=900`; on the PostgreSQL test server, a data source whose
  sign-in is a stand-in provider connects with the token it hands out and asks for a new one
  on the next connection; the dialog's choice is written to and read from
  `data_sources.toml`.
- **C0e — Cost guards per data source** (built): `Connection::full_scan` becomes
  `Connection::estimate_cost`, answering with a `CostEstimate`: a whole-table read (N5's
  `FullScan`), or the bytes a statement will scan (BigQuery's dry run in C4; Athena reports
  them after the run). The data source's `CostGuard` gains a byte limit beside its whole-table
  switch, and judges an estimate in one pure function that every caller uses: the console's
  question, Run to file's and the MCP server's refusals, and the engine's automatic runs.
  `Event::ScanHeld` and `ScanApproval` become `Event::CostHeld` and `CostApproval`, with
  **Open data**'s approval (reads a page at a time) still asking about bytes, since a page of a
  byte-billed result costs the whole query. No engine estimates bytes yet, so the limit has no
  field in the dialog until C3 or C4 brings one; it is read from and written to the file as
  `ask_above_bytes`, beside N5's `cost_guard`, which keeps its key.
  **Exit:** DynamoDB's guard works as before through the new names, with its tests unchanged
  in substance; the judging function's table of cases covers both kinds of estimate, each
  approval and the limit's edges; a `cost_guard = "off"` written before C0 still reads.
- **C0f — Queries as jobs** (built): a `job` module in `dbrover-core` with a `JobService` interface
  (submit a statement, poll it by its `JobId`, page through its result, cancel it) and a
  `JobCursor` and `JobCancel` built once on it, which C3 to C6's engines implement instead of
  each writing its own polling. While a statement runs, the engine asks the connection's
  progress handle what it has done (rows and bytes read, elapsed time) once a second and sends
  it as `Event::StatementProgress`; the console's status line shows it beside the elapsed time.
  ClickHouse is the first user: its progress is read from `system.processes` by the statement's
  `query_id`, the same id its cancel already kills it by.
  **Exit:** a fake service in `dbrover-core`'s tests submits, polls with a growing pause,
  pages through three pages and cancels by id, and a failed job's message reaches the cursor;
  on the ClickHouse test server, a slow `SELECT` reports rows read before it ends, and cancel
  still stops it.
- **C0g — Searching a catalog without loading it** (built): `Connection::search_catalog` finds
  objects by name anywhere in the connected database, on the server, a hundred at most; drivers
  that can't return `None`, and the explorer filters what it has loaded, as before. PostgreSQL
  searches the tables, views, materialized views and sequences of every schema of its database
  (functions are left out: their names carry their arguments), and SQLite the tables and views
  of every attached schema, so the explorer is tested without a server. Once the filter box's
  typing pauses, each connected data source that searches shows **Found on the server** under
  its row: the matches the tree doesn't already show, each with its schema beside it, acting as
  the node itself (Open data, Show definition, its menu, expanding it). Typing never connects a
  data source, and levels still load only when expanded. The filter box's hint becomes **Filter,
  or search the server**.
  **Exit:** on SQLite in a kittest, a table in a schema never expanded is found from the filter
  box and opened; on the PostgreSQL test server, a search among 2,500 tables and a second schema
  returns the matches with their paths, capped, with the server's case-insensitive match; a
  conformance check that each match is the node its level lists.
- **C0h — Manual and demo note** (built): a chapter, **Cloud sign-in and costs**, on signing in with
  a cloud account, the cost guard, the progress line and searching the explorer, and the C0 demo
  note in the roadmap.

**Exit:** an RDS PostgreSQL database connects with an AWS profile and no password, and keeps
working past the token's 15-minute lifetime. C0 can only show this with stand-ins (C0d's exit);
trying it against RDS, Cloud SQL and Azure Database with real accounts is left to the user
before release, as N5's IAM Identity Center check was.

### C1 — Managed databases

Started on 2026-11-03, after C0. Every service in
[Which services](#which-services-and-in-what-order), item 1, through a driver DbRover already
has: the work is in what each service's catalog, defaults and sign-in do differently, and in
presets that fill the data source dialog with them.

What differs, service by service, as their documentation describes it (none of it tried
against the services while planning):

| Service | Driver | Port | TLS | Sign-in | What differs |
| --- | --- | --- | --- | --- | --- |
| Amazon RDS and Aurora, PostgreSQL | PostgreSQL | 5432 | `require` | password, AWS IAM | Certificates from Amazon RDS's own authority, so `verify-full` needs its bundle. |
| Amazon RDS and Aurora, MySQL | MySQL | 3306 | `require` | password, AWS IAM | The same authority; IAM needs TLS (C0d). |
| Amazon Redshift, provisioned and Serverless | PostgreSQL | 5439 | `verify-full` | password | PostgreSQL 8.0's protocol with a catalog of its own: no sequences, indexes or triggers in `pg_class`, external (Spectrum) tables and late-binding views outside it, the `svv_all_*` views covering all of them, `SHOW TABLE` for a table's DDL, and no arrays as parameters. |
| Cloud SQL for PostgreSQL and MySQL | PostgreSQL, MySQL | 5432, 3306 | `require` | password, Google Cloud | A certificate per instance, signed by the instance's own authority and naming no host, so `verify-full` needs the Auth Proxy or its `server-ca.pem`. |
| Cloud SQL for SQL Server | SQL Server | 1433 | `require` | password | No IAM sign-in for SQL Server. |
| Azure Database for PostgreSQL and MySQL (flexible server) | PostgreSQL, MySQL | 5432, 3306 | `verify-full` | password, Entra ID | Public authorities; the user is the plain name, since single server's `user@server` is retired. |
| Azure SQL Database | SQL Server | 1433 | `verify-full` | password, Entra ID | Inside Azure the gateway redirects the login to the database's node (ports 11000 to 11999), which the driver already follows once on a direct route. |
| Azure Synapse, dedicated and serverless SQL pools | SQL Server | 1433 | `verify-full` | password, Entra ID | Part of T-SQL's catalog views and DDL: no foreign keys, check constraints, triggers, sequences or synonyms, and no reading another database's catalog in a dedicated pool. |
| Microsoft Fabric, warehouse and SQL analytics endpoint | SQL Server | 1433 | `verify-full` | Entra ID only | As Synapse, and no indexes; the SQL analytics endpoint's tables are read-only. |
| Neon | PostgreSQL | 5432 | `verify-full` | password | A host with `-pooler` is PgBouncer in transaction mode; the endpoint is found from TLS's server name, which DbRover always sends. |
| Supabase | PostgreSQL | 5432 | `require` | password | The pooler (Supavisor) keeps a session on 5432 and is in transaction mode on 6543, and its user is `postgres.<project>`; the certificate is from Supabase's own authority. |
| ClickHouse Cloud | ClickHouse | 8443 | `verify-full` | password | HTTPS only, with public authorities; user `default`; an idle service wakes on the first request, which can take many seconds. |

Two fixes the list asked for are smaller than the plan feared: Azure SQL's gateway redirect is
already followed by the SQL Server driver (one redirect, on a direct route; a tunnel says it
can't reach the node), and ClickHouse Cloud's TLS is HTTPS on its own port, which the
ClickHouse driver and its TLS test server already cover. C1 gives both their presets and their
manual pages, and nothing more.

#### Recognising a service

The driver, not the data source's settings, decides what a server is: PostgreSQL's
`version()` names Redshift, and SQL Server's `SERVERPROPERTY('EngineEdition')` tells Azure SQL
(5), a Synapse dedicated pool (6), and a Synapse serverless pool or Fabric (11), told apart by
Fabric's host name. A data source that reaches the service through an SSH tunnel, a private
endpoint or a host name of its own is recognised all the same. The connection's `ServerInfo`
carries what was found, so the explorer and the object helpers read it as they read the
engine's capabilities. Presets only fill in the dialog; nothing names the service in
`data_sources.toml`. A pooler can't be recognised (it passes the server's own answers on), so
the PostgreSQL driver is made to work behind one whether or not there is one (C1c).

#### Testing without an account

No layer uses a cloud account, reads the machine's cloud sign-ins (`~/.aws`,
`~/.config/gcloud`, the Azure CLI's caches) or signs in anywhere. Each difference is tried on
the closest local stand-in, and the plan and the demo note say which it was:

- **Poolers:** PgBouncer in transaction mode with prepared statements off, in front of the
  PostgreSQL test server, stands in for Neon's and Supabase's poolers. Supavisor isn't
  PgBouncer, so Supabase's own pooler is tried by hand.
- **Redshift:** its catalog code runs against PostgreSQL with stand-in `svv_*` views made from
  `information_schema`, in a schema of the test database, so the queries and the tree are
  tried; `SHOW TABLE` and the real views' columns are checked against Redshift's documentation
  and tried by hand.
- **Synapse and Fabric:** the narrowed catalog and helpers run on the SQL Server test server
  with the service forced, which shows their queries are T-SQL that only reads the views each
  warehouse has; recognising them is tested on `SERVERPROPERTY` values from Microsoft's
  documentation.
- **Presets:** a table test per service (driver, port, TLS, sign-ins, the host names it
  recognises), and a check that each preset makes a data source that saves and reads back.
- **ClickHouse Cloud's TLS:** the existing ClickHouse TLS test server, with the preset's
  `verify-full` and the test authority.

What only a real account shows is the C1 demo note's list for the user: each service connects,
browses and runs the conformance suite (`dbrover-core::conformance`).

#### Layers

Each layer is one pull request in a stack, useful and tested on its own, with no cloud account.

- **C1a — Plan:** this section, C1's rows in [Decisions](#decisions) and [Risks](#risks), and
  the roadmap's entry in layers.
- **C1b — Managed services** (built): a `ManagedService` table in `dbrover-core`, one row per service
  above, in the providers' order: its driver, port, TLS mode, the sign-ins it takes and the
  host names that recognise it (`*.rds.amazonaws.com`, `*.redshift-serverless.amazonaws.com`,
  `*.database.windows.net`, `*-pooler.*.neon.tech`, `*.clickhouse.cloud`, …). Applying a
  service to a data source's settings sets those, and keeps the host, user and database the
  user typed. `ServerInfo` gains the service a connection found itself on, `None` for a plain
  engine.
  **Exit:** a table test per service; a host name of each pattern is recognised and others
  aren't; each service's settings save to and read from `data_sources.toml`.
- **C1c — PostgreSQL behind a transaction pooler** (built): the driver's own queries (the explorer,
  table descriptions, roles) become unnamed statements, sent with their types in one round
  trip (tokio-postgres's `query_typed`), so no prepared statement outlives the transaction a
  pooler gives the connection, and each is one round trip instead of two. Checking a
  console's statement becomes `PREPARE` and `DEALLOCATE` in one message, so both run on the
  same server connection. Nothing is saved to say a pooler is there: the driver behaves the
  same with or without one. Read-only data sources work as before, since their guard is a
  read-only transaction (W11) and not a setting of the session. A `pgbouncer` test server
  joins `docker-compose.yml` in transaction mode with prepared statements off.
  **Exit:** through PgBouncer, two connections browse the catalog, describe tables and check
  statements in turn on the same server connection without "prepared statement does not
  exist" or "already exists"; a read-only console still refuses writes; the conformance suite
  passes through it.
  **As built:** the stand-in is PgBouncer with two server connections used in turn, which
  reproduced `prepared statement "s2" does not exist` before the change (one server connection
  hid it). The conformance suite's checks keep temporary tables across statements, which no
  transaction pooler keeps, so they run on the direct server; through PgBouncer the test checks
  each of the driver's own queries on two connections in turn, a statement check with its
  error position, and a read-only transaction refusing a write.
- **C1d — Redshift** (built): the PostgreSQL driver recognises Redshift from `version()` and browses it
  through `svv_redshift_databases`, `svv_all_schemas`, `svv_all_tables` and
  `svv_all_columns`: databases, schemas, then tables (local and external) and views with their
  columns. Definitions come from `SHOW TABLE` and `SHOW VIEW`; searching the server (C0g)
  uses `svv_all_tables`. Materialized views, functions and procedures, and the object
  helpers' Redshift DDL, wait for someone to need them; the explorer offers no helper on
  Redshift rather than PostgreSQL's.
  **Exit:** the Redshift catalog walks a test database with stand-in `svv_*` views, and every
  node it lists is one its level lists again (the conformance walk); `version()` strings from
  Redshift's documentation are recognised and PostgreSQL's aren't.
  **As built:** Redshift has no roles folder, and its tables open read-only: PostgreSQL's table
  description reads catalogs Redshift lacks, and Redshift's own is left for later. The walk
  checks every node's path but not definitions, since `SHOW TABLE` is Redshift's alone.
- **C1e — Synapse and Fabric** (built): the SQL Server driver recognises them (`EngineEdition` and the
  host), lists only the folders each has (no sequences, synonyms or triggers; no indexes on
  Fabric), leaves out the constraint kinds each lacks, and reads only the connected database's
  catalog where another's can't be read (a dedicated pool). The object helpers' capabilities
  are narrowed for them: no foreign keys or checks on Synapse, no indexes on Fabric, foreign
  keys `NOT ENFORCED` on Fabric. Fabric's preset signs in only with Entra ID, and the dialog
  refuses a password for a Fabric host.
  **Exit:** recognition from each `EngineEdition` and host; on the SQL Server test server with
  each warehouse forced, the explorer walks the narrowed tree with no query failing; the
  narrowed capabilities hide the helpers each lacks.
- **C1f — Presets in the data source dialog** (built): **New data source** gains a **Cloud service**
  submenu, by provider (AWS, Google Cloud, Azure, then the others), opening the dialog with
  the service's settings; the dialog's **Service** row shows the service its host is
  recognised as, and choosing one there applies it. A hint under the host says what the service expects (`verify-full` needs RDS's
  bundle, Supabase's user is `postgres.<project>`).
  **Exit:** a kittest opens each service from the menu and sees its driver, port, TLS and
  sign-in in the form; typing a Neon pooler host shows Neon; saving writes them.
  **As built:** a submenu per cloud in **New data source** (**Amazon Web Services**, **Google
  Cloud**, **Microsoft Azure**, **Other cloud services**) rather than one **Cloud service**
  submenu, which with fifteen services was taller than a 740-point window. The **Service** row
  shows only for a data source on a service (chosen there, or named by its host), so a plain
  server's dialog keeps the height a 900-point window only just holds. Each service's preset is
  checked by a table test of the form; the kittest adds a Fabric warehouse from its menu.
- **C1g — Manual and demo note** (built): a page per provider in the Data sources part (Amazon Web
  Services, Google Cloud, Microsoft Azure, and Neon, Supabase and ClickHouse Cloud), each
  saying what DbRover does differently there and what wasn't tried, and the C1 demo note in
  the roadmap.

**Exit:** each service on the list connects, browses and runs the conformance suite where an
account is available; a short page in the manual per provider. C1 can only show this with
stand-ins (each layer's exit); trying the services with real accounts is left to the user
before release, as C0's sign-ins were.

### C2 — Object storage and table formats (DuckDB)

Started on 2026-11-04, after C1. DuckDB reads Parquet, CSV and JSON from S3, Google Cloud
Storage and Azure Blob Storage, and Iceberg and Delta tables, through extensions it downloads
on first use. C2 gives a DuckDB data source a bucket: C0's sign-ins become DuckDB's secrets,
the bucket shows in the explorer, and its files and tables open like any table. MotherDuck
comes through the same driver, as a third kind of DuckDB database.

#### What DuckDB does, as tried on 2026-11-04

Tried with the library DbRover links (DuckDB 1.5.6's prebuilt library for macOS arm64, as CI
and the release link it; `docs/duckdb-prebuilt.md`) against MinIO, fake-gcs-server and
Azurite in local containers, with no cloud account:

| Question | What DuckDB does |
| --- | --- |
| Extensions in the build | Only `core_functions`, `parquet`, `json`, `icu` and `autocomplete` are linked in. `httpfs` (S3, Google Cloud Storage, HTTP), `azure`, `iceberg` (and `avro`, which it loads), `delta` and `motherduck` are downloaded from `extensions.duckdb.org`, signed by DuckDB and checked against that signature, the first time a statement needs them (`autoinstall_known_extensions`, on by default). All of them installed and loaded. |
| Their size | `httpfs` 16 MB, `iceberg` 34 MB and `avro` 8 MB, `delta` 65 MB, `azure` 13 MB, `motherduck` 10 MB, each downloaded once per DuckDB version. |
| Where they are kept | DuckDB's own folder, `~/.duckdb/extensions/v1.5.6/<platform>/` (`osx_arm64`, `linux_amd64`, `windows_amd64`), shared with DuckDB's command-line client and Python package; a new DuckDB version downloads its own. |
| Offline | The statement that needs the extension fails with DuckDB's *Extension Autoloading Error*, naming the extension and the address it tried; nothing else is affected, and the next statement tries again. Making an S3 or Google Cloud Storage secret needs `httpfs` too, so it fails the same way. |
| Credentials | A temporary secret, kept in memory: `CREATE TEMPORARY SECRET (TYPE s3, KEY_ID …, SECRET …, SESSION_TOKEN …, REGION …, ENDPOINT …)`; `TYPE gcs` takes a `BEARER_TOKEN`, which is C0's Google token; `TYPE azure` with `PROVIDER access_token` takes an `ACCESS_TOKEN`, which is C0's Entra ID token. `duckdb_secrets()` shows every secret's values as `redacted`. |
| MinIO and other S3-compatible stores | `ENDPOINT`, `URL_STYLE 'path'` and `USE_SSL false` reach MinIO on `localhost`. Reading and writing Parquet, and globs such as `s3://bucket/sales/*/*.parquet`, work. |
| Listing a bucket | `glob('s3://bucket/*')` lists only the files at that level and no folders, and `glob('s3://bucket/**')` lists every key under the prefix: DuckDB asks S3 for every key below the glob's fixed prefix, with no delimiter, and matches them itself. Fine for a query, no good for a tree. |
| Iceberg | `iceberg_scan` reads a table from its metadata file (`…/metadata/00002-….metadata.json`) on MinIO. Given the table's folder alone, it needs `metadata/version-hint.text`, which Hadoop-style catalogs write and pyiceberg's SQL catalog, Glue and REST catalogs don't; otherwise it refuses unless `unsafe_enable_version_guessing` is set. |
| Delta | `delta_scan('s3://bucket/products')` reads a delta-rs table on MinIO with the same S3 secret. |
| Google Cloud Storage stand-in | fake-gcs-server (25 MB to download) answers DuckDB's reads and its listing with a made-up token, but not its writes. |
| Azure stand-in | Azurite answers the `azure` extension, but its image is 427 MB. |

#### How a bucket is browsed

DuckDB can't list a level of a bucket, so DbRover lists it itself, over HTTPS with the same
credentials it gives DuckDB: S3's `ListObjectsV2`, signed with SigV4 (AWS's own signer, already
in the build for C0's RDS tokens), Google Cloud Storage's JSON API and Azure's List Blobs, each
with `/` as the delimiter. One request lists a level, a thousand entries at a time
(N0a's page), so a bucket of millions of keys loads only the levels that are expanded, as fast
as the first level of a small one.

- The bucket is a node beside the DuckDB database's own, labelled with its name. Prefixes are
  folders, and files are leaves with their size beside them.
- A file DuckDB reads (`.parquet`, `.csv`, `.tsv`, `.json`, `.jsonl`, `.ndjson`, compressed or
  not) opens with **Open data** as `SELECT * FROM 's3://bucket/path/file.parquet'`, and expands
  to its columns, which `DESCRIBE` reads from the file's footer or first rows.
- A folder holding `_delta_log/` is a Delta table, and one holding `metadata/` with
  `*.metadata.json` files an Iceberg table: the folder's first child is then the table, which
  opens with `delta_scan` or with `iceberg_scan` on the newest metadata file, found by listing
  the metadata folder. A `*.metadata.json` file opens with `iceberg_scan` too.
- The explorer's filter is applied to each page of a level as it loads. The providers filter
  only by a key's start, with case, and the explorer's filter keeps any name that contains it,
  without, so sending it would change what it finds.
- Nothing is read to draw the tree but the listings: no file is opened until it is expanded
  or opened.

#### Signing in to a bucket

| Provider | Sign-ins | DuckDB secret |
| --- | --- | --- |
| Amazon S3 | an AWS profile or the default chain (C0), an access key whose secret is in the keychain (MinIO, Cloudflare R2 and other S3-compatible stores), or none, for public buckets | `TYPE s3` with the key, secret and session token |
| Google Cloud Storage | Application Default Credentials or a key file (C0b), or none | `TYPE gcs` with the access token as `BEARER_TOKEN` |
| Azure Blob Storage | the Azure CLI's or Azure Developer CLI's sign-in (C0c), for the storage resource, or none | `TYPE azure`, `PROVIDER access_token`, and the account name |

The secret is made when the connection opens and made again before a statement once the
credentials have less than five minutes left (C0's margin): AWS's SDK says when a profile's
role or SSO credentials expire, and C0's tokens carry their expiry. It is always temporary,
and `allow_persistent_secrets` is turned off, so DuckDB never writes one to
`~/.duckdb/stored_secrets` nor loads one from there. The statement that makes it is DbRover's
own, so it reaches neither the history nor the log, and an error making it is reported without
DuckDB's echo of the statement.

#### Testing without an account

- **S3:** MinIO in `docker-compose.yml`, with a bucket that starts with checked-in fixtures:
  Parquet files under a partitioned path, a delta-rs table, and an Iceberg table written by
  pyiceberg against MinIO (its metadata names `s3://dbrover/…`, so the bucket keeps that
  name). MinIO's own images were withdrawn from Docker Hub and Quay in 2025; the
  `pgsty/minio` build of the same server (54 MB to download, `mc` included) stands in, pinned
  to a release.
- **Google Cloud Storage:** fake-gcs-server, which DuckDB reads from; listing is tried against
  it too. Writing isn't, as it doesn't take DuckDB's.
- **Azure Blob Storage:** not in CI, since Azurite is 427 MB. The listing's request and its
  answers are unit-tested with answers in Azure's documented XML, and reading is tried by hand
  against Azurite.
- **Credentials:** the AWS sign-in with C0's test credentials files and an empty environment;
  Google and Entra ID with C0's stand-ins. None reads the machine's own sign-in.
- **MotherDuck:** needs an account, so only the connection string and the token's handling are
  tested; connecting is left to the user, as the demo note says.
- **CI:** the tests that read buckets run where the MinIO and fake-gcs-server variables are
  set, which is the Linux check, as for every test server. They download `httpfs`, `iceberg`,
  `avro` and `delta` (about 125 MB, a few seconds on GitHub's runners) from DuckDB on each
  run; if that turns out flaky, the extension folder is cached by DuckDB version.

#### Layers

Each layer is one pull request in a stack, useful and tested on its own, with no cloud account.

- **C2a — Plan:** this section, C2's rows in [Decisions](#decisions) and [Risks](#risks), and
  the roadmap's entry in layers.
- **C2b — A bucket in a DuckDB data source's settings:** `DuckDbConfig` gains an optional
  `storage`: the provider (S3, Google Cloud Storage or Azure Blob Storage), the bucket (an
  Azure account and container), a region, an endpoint for S3-compatible stores and stand-ins,
  and the sign-in. Written to `data_sources.toml` as `[data_source.storage]`, with
  placeholders (W9) resolved in each field; an access key's secret goes to the keychain as the
  data source's password.
  **Exit:** each provider and sign-in saves and reads back; a data source written before C2
  reads as before; the `Display` of a data source names the bucket and never a secret.
- **C2c — Reading S3 through DuckDB:** the DuckDB driver makes the bucket's secret from the
  sign-in (C0's AWS chain or profile, the access key and its secret, or none), makes it again
  before it expires, and turns persistent secrets off. An extension that couldn't be
  downloaded is reported as such, with what to do offline. MinIO joins the test servers with
  its fixtures.
  **Exit:** on MinIO, `SELECT count(*) FROM 's3://dbrover/sales/*/*.parquet'` counts the
  fixtures' rows through a data source with an access key, and fails with MinIO's refusal
  without it; a secret near its expiry is made again before the next statement; no secret is
  persistent; the error for an extension that can't be downloaded names it.
  **As built:** the secret is scoped to the bucket (`SCOPE 's3://<bucket>'`), so the data
  source's credentials and endpoint apply to it alone, and a console can still read another
  bucket with a secret of its own. Every DuckDB database DbRover opens, buckets or not, starts
  with `allow_persistent_secrets` off. A statement naming a remote address (`://`) isn't
  checked as it is typed, since preparing it reads the file's footer from the bucket; its
  errors show when it runs. The `minio` test server is healthy 1.8 s after `docker compose up`
  on a laptop, and its image is 54 MB to download.
- **C2d — The bucket in the explorer:** S3's listing with a delimiter, a level at a time and a
  thousand entries a page; folders, files and their columns; **Open data** on a file.
  **Exit:** on MinIO, the explorer's levels list the fixtures' folders and files with paging
  and a prefix filter; a Parquet file's columns are its schema's; the conformance walk passes
  on every node; the listing's request is signed as AWS's signer signs it.
  **As built:** the listing is `dbrover-cloud`'s `storage` module: `ListObjectsV2` signed by
  `aws-sigv4` (the signature checked against a separate SigV4 in Python's standard library),
  read with `roxmltree`, virtual-hosted on AWS unless the bucket's name has a dot, by path at
  an endpoint, and asked again in the bucket's own region when S3 answers with a redirect
  naming it. The bucket's node is named by its address (`s3://dbrover`) and labelled by its
  name, so a path alone says where an object is, and **Open data** on a file is
  `SELECT * FROM '<address>'`. A file's columns are DuckDB's `DESCRIBE` of that, so a file in
  a Hive-style folder (`year=2025/`) has the partition's column too, as its rows do.
  `Connection::children`, which wants a level whole (the conformance walk, the MCP server),
  lists ten pages at most and logs that it stopped; the explorer pages through all of it.
- **C2e — Iceberg and Delta tables:** the explorer's table nodes for both formats, opened with
  `iceberg_scan` and `delta_scan`.
  **Exit:** on MinIO, the fixtures' Iceberg and Delta tables are found from their folders and
  **Open data** reads their rows: C2's exit, in CI.
  **As built:** the table is the first node of its folder's first page, labelled with the
  folder's name, beside the folder's own keys (`_delta_log/`, `data/`, `metadata/`), which stay
  browsable. Its path's last segment names what DuckDB reads (the newest metadata file, or
  nothing for Delta), so `object_source` in `dbrover-core` turns any bucket path into the
  `FROM` clause that both **Open data** and the table's columns use. The newest Iceberg
  metadata file is the highest version among `NNNNN-….metadata.json` or `vN.metadata.json`,
  from at most twenty pages of the metadata folder. The fixtures: an Iceberg table written by
  pyiceberg's SQL catalog against MinIO, and a Delta table written by delta-rs, 60 KB in all
  (`docker/minio/README.md`).
- **C2f — Google Cloud Storage and Azure Blob Storage:** the `gcs` secret from C0's Google
  token and the listing over the JSON API, tried on fake-gcs-server, which joins the test
  servers; the `azure` secret from an Entra ID token for Azure Storage, and List Blobs.
  **Exit:** on fake-gcs-server, a Parquet file is read and its bucket listed with a stand-in
  token; Azure's listing reads documented answers, pages with its marker, and sends the token
  only over HTTPS.
  **As built:** `dbrover-cloud`'s `storage` module gains `GcsLister` (the JSON API's
  `objects.list`) and `AzureLister` (List Blobs, `x-ms-version: 2023-11-03`), and a `Lister`
  over the three. C0c's Entra ID sign-in gains Azure Storage's resource
  (`https://storage.azure.com/.default`); C0b's Google token already has the
  `cloud-platform` scope. Tokens are cached for the app's lifetime per sign-in, as C0's are
  for databases, so consoles opened in a row don't each run `az`. The `fake-gcs` test server
  (`fsouza/fake-gcs-server:1.56.1`, 25 MB, healthy in under 2 s) serves MinIO's fixtures from
  the same folder; it ignores `maxResults` when it lists prefixes, so paging is tried on Google's
  documented answers instead. Nothing touches Azure or Azurite: the `azure` secret's form was
  tried against DuckDB, and listing on documented XML.
- **C2g — MotherDuck:** a DuckDB data source's database can be a MotherDuck database (`md:`
  and its name), signed in with a token kept in the keychain as its password and handed to
  DuckDB as `motherduck_token`, never in the saved settings.
  **Exit:** the connection string for each case, and the token's absence from every `Debug`,
  `Display` and error; connecting to MotherDuck is tried by hand only.
  **As built:** written as `database = "motherduck"` with `motherduck_database = "<name>"`
  (empty for the account's default, `my_db`). DuckDB opens `md:<name>` with the token as its
  `motherduck_token` setting, as MotherDuck documents for its clients; an in-memory DuckDB
  refuses that setting, since only an `md:` path loads the extension that reads it, so it
  couldn't be tried without contacting MotherDuck. The dialog's **MotherDuck** choice, with
  **Name** and **Token**, came forward from C2h, since the dialog has to show every kind of
  DuckDB database. A read-only MotherDuck data source has the statement check only
  (`Storage::Hosted`, like a database in memory), so the MCP server doesn't serve it; a report
  can't attach one. A data source has one password, so a MotherDuck database's bucket can't
  sign in with an access key (an AWS profile, Google Cloud or Azure works).
- **C2h — The data source dialog:** the DuckDB dialog gains a **Bucket** section (provider,
  bucket, region, endpoint, sign-in); MotherDuck beside **File** and **In memory** came with
  C2g.
  **Exit:** a kittest adds an S3 bucket with an access key and a MotherDuck database, and
  each saves as typed.
  **As built:** **Read from a bucket** opens the section: **Provider**, then **Bucket name**,
  **Region** and **Endpoint** (S3), **Bucket name** and **Endpoint** (Google Cloud Storage),
  or **Account**, **Container** and **Endpoint** (Azure), and **Sign in with**, offering each
  provider's own sign-ins (AWS's default chain, an AWS profile, an access key and its **Secret
  key**, Application Default Credentials, a credentials file, Microsoft Entra ID through `az`
  or `azd`, or none). Every field takes `${NAME}` placeholders and shows what they resolve to.
  Each provider's fields are kept while another is chosen. A MotherDuck database's bucket
  can't sign in with an access key (one password per data source), which saving says. The
  kittest adds the S3 bucket; MotherDuck's rows are C2g's, tested in the form.
- **C2i — Manual and demo note** (built): a page in the manual's Data sources part, **Object
  storage and MotherDuck**, and the C2 demo note in the roadmap.

**Exit:** query `s3://bucket/path/*.parquet` and an Iceberg table from a MinIO container in CI
with no AWS account (C2c and C2e). S3 itself, Google Cloud Storage, Azure Blob Storage and
MotherDuck are tried by hand with real accounts, before release, as C0's and C1's services
were.

### C3 — Athena and Trino

Started on 2026-11-05, after C2 and the work the user put ahead of it (CI fixes, reports, W13).
Two engines with one dialect: Athena, AWS's query service, through AWS's API with C0's AWS
sign-in; then Trino, over its own HTTP protocol, which also covers Starburst and Presto.
Athena's engine is Trino's (engine version 3), so its queries are Trino's SQL; its DDL is
Hive's, with backquoted names.

#### What the two services do, from their documentation

Read from AWS's Athena API reference and Trino's client protocol documentation on 2026-11-05.
Trino's answers were tried against its container (`trinodb/trino:484`); Athena's can't be tried
without an account, so nothing below about Athena has been seen working.

| Question | Athena | Trino |
| --- | --- | --- |
| Running a statement | `StartQueryExecution` with the workgroup, the catalog and database, and the output location, answering with an id at once; `GetQueryExecution` says where it is (`QUEUED`, `RUNNING`, `SUCCEEDED`, `FAILED`, `CANCELLED`); `StopQueryExecution` stops it. | `POST /v1/statement` with the statement as the body, then `GET` each answer's `nextUri` until there is none; `DELETE` on `nextUri` stops it. A query finishes only once its client has read its result. |
| Results | `GetQueryResults`, up to 1,000 rows a page with a `NextToken`, every value as text (`VarCharValue`), a `NULL` as no value at all; a `SELECT`'s first row repeats the column names. The whole result is also a CSV file under the output location. | Pages of JSON arrays inside the same answers, as the query produces them: numbers as JSON numbers, decimals and `NaN` as strings, arrays and rows as JSON. Tried: `9223372036854775807` keeps every digit, `'1.50'` its zero. |
| Where results go | An S3 location, the workgroup's or the request's; a workgroup that enforces its own ignores the request's. Workgroups with managed query results need none. | Nowhere: the coordinator hands them over. Its newer spooled protocol, which writes them to object storage, is used only by clients that ask for it. |
| What a query read | `Statistics.DataScannedInBytes`, which Athena bills at $5 a TB with 10 MB at least; failed queries and DDL cost nothing, a cancelled query what it scanned. Whether it grows while the query runs, as Athena's console suggests, is to be seen live. | `stats.processedRows` and `stats.processedBytes` in every answer. Trino bills nothing itself; Starburst Galaxy bills a cluster's time. |
| Limits | A workgroup's `BytesScannedCutoffPerQuery` cancels any query that scans more; no request can set one of its own. | None. |
| Catalog | `ListDataCatalogs`, `ListDatabases`, `ListTableMetadata` (50 a page, with a regular expression on names) and `GetTableMetadata`: the Glue Data Catalog and federated catalogs, with columns, partition keys and the table's kind, through Athena's own API. | `SHOW CATALOGS`, then each catalog's `information_schema`: schemata, tables (`BASE TABLE`, `VIEW`) and columns; `SHOW CREATE TABLE`, `SHOW CREATE VIEW`. |
| Session | None: each query names its catalog and database. | Headers, sent back and forth: `X-Trino-User`, the catalog and schema (changed by `USE`), session properties (`SET SESSION`), prepared statements and the transaction's id. Presto spells them `X-Presto-…`. |
| Errors | A message, with `line 1:8:` before Trino's own when the query couldn't be read, and a category (system, user, other). | A message, a name and an `errorLocation` (line and column). |
| Checking without running | Only by running something: `EXPLAIN` is itself a query in the workgroup's history. | `EXPLAIN (TYPE VALIDATE)` plans without running. |
| Sign-in | SigV4, from C0's AWS sign-in. | A user always; a password (HTTP basic) or a JWT only over HTTPS. Starburst Galaxy takes a user and a password, over HTTPS on 443. |
| A local server | None. LocalStack's Athena is in its paid edition, and Moto answers the API without running SQL. | `trinodb/trino:484`: 1.04 GB to download, 2.4 GB on disk, accepting queries 7 s after `docker run` on a laptop, with about 1 GB of memory, and the `memory`, `tpch` and `tpcds` catalogs built in. |

#### How the pieces fit

- **Athena runs on C0's jobs.** Its four calls are `JobService`'s (C0f): submit, poll, page,
  cancel. `Jobs` does the polling, and the cursor, cancel and progress handles come with it.
- **Trino doesn't.** A Trino query ends only once its result has been read, so it can't be
  polled until done and then paged. Its cursor follows `nextUri` itself, a page as the console
  asks for one, as the ClickHouse driver reads its stream; its cancel and progress come from
  the same answers.
- **One dialect.** `Dialect::Trino` in `dbrover-sql`, for both: Trino's quoting, functions,
  `EXPLAIN` and system schemas. The lexer also takes backquoted names, which Athena's DDL uses
  and Trino refuses with its own error.
- **Catalogs on top.** Both explorers start with catalogs: Athena's `AwsDataCatalog` and any
  federated ones, Trino's `SHOW CATALOGS`. Under a catalog come its databases (Athena) or
  schemas (Trino), then tables and views, then columns, with Athena's partition keys marked.
  A level is paged where it can grow large (Athena's tables, 50 a request).
- **Rows as text, as today.** Neither API gives Arrow: Athena's values are text already, and
  Trino's JSON reads as text the way ClickHouse's does. See [RS6](#rows-and-columnar-batches).

#### Rows and columnar batches

The roadmap's RS6 (columnar sources, [Reports at scale](reports-at-scale.md)) was to come
before C3, so C3 to C6 would give Arrow batches from the start. RS6 isn't built, and the user
chose on 2026-11-05 to start C3 now. C3 doesn't need it:

- Athena's `GetQueryResults` and Trino's JSON protocol are row-shaped text. Neither has a
  columnar answer to give, so a `next_batch` on their cursors would only convert text.
- Athena's fast path for a large result is a file, not a batch: it writes every result to S3
  as CSV, or Parquet with `UNLOAD`. Reading those is RS7's handoff through a bucket, with C2's
  DuckDB, not RS6's — built on 2026-11-16 (RS7f), with `handoff` on a report's `[[source]]`.
- Trino's isn't. Its spooled protocol writes *segments* of the same JSON rows to the server's
  own spooling location, at opaque addresses the client reads and then acknowledges, in
  `json`, `json+lz4` or `json+zstd` — not files a table is read from, and not a prefix a report
  can name, so RS7 carries no handoff for Trino
  ([the handoff against today's code](reports-at-scale.md#the-handoff-against-todays-code)).
  What spooling would give Trino is a faster transport of the rows it already answers with,
  which is this driver's own later layer if a user needs it.

So C3 delivers rows through `ResultCursor::next_page`, as every engine does today. The seam RS6
fills later is the cursor itself: RS6 adds `next_batch` beside `next_page`, answering `None` by
default, so C3's cursors need no change, and RS7's handoff can read an Athena job's result file
from the output location its `GetQueryExecution` names. RS6's entry now says it comes before
C5 and C6, whose services do answer in Arrow (Snowflake's result chunks, Databricks's
`ARROW_STREAM`); C5 found that only Snowflake's connectors' private protocol does, and its SQL
API answers in JSON (see [C5's note](#rows-and-columnar-batches-in-c5)). C4 didn't choose BigQuery's Storage Read API (see
[C4's note](#rows-and-columnar-batches-in-c4)), so it doesn't need RS6 either.

#### Bytes scanned and the cost limit

C0e left the byte limit (`ask_above_bytes`) without a field until an engine reported bytes.
Athena reports them only once a query runs, so the limit can't be asked about before; it
becomes the per-query limit the workgroup would otherwise set:

- When the connection opens, `GetWorkGroup` reads the workgroup's own
  `BytesScannedCutoffPerQuery`. If it has one, Athena enforces it, and the data source's
  limit isn't used; the dialog's hint says so.
- If it has none and the data source has a limit, DbRover stops a query (`StopQueryExecution`)
  at the first poll that finds it past the limit, and the statement fails with what it scanned
  and the limit. Polls are at most two seconds apart (C0f), so a query may scan up to two
  seconds more than the limit before it stops, and Athena bills what it scanned; the manual
  says to set the workgroup's limit where that matters.
- Every finished statement shows what it scanned beside its rows and time, in the console and
  the history, from the job's last poll: a summary gains the job's progress. Trino shows its
  `processedBytes` the same way, with no limit, since Trino doesn't bill by them.
- Nothing that DbRover runs by itself on Athena scans a table: the explorer reads Athena's
  catalog API, which is free, and **Open data** adds a `LIMIT`. **Show definition** runs
  `SHOW CREATE TABLE`, which is DDL and free. A row count, an export or Run to file is the
  user's own statement, held by the limit like any other.

#### Testing without an account

- **Athena: exchanges replayed by a server on this machine.** A test server on `127.0.0.1`
  answers the AWS SDK's requests from files of exchanges, each a request (Athena's operation,
  from `X-Amz-Target`, and the parts of its JSON body that matter) and the answer to give,
  checking that each request came in the order and with the body the file says. The data
  source points at it as an endpoint and signs in with made-up keys, as DynamoDB's tests do
  with DynamoDB Local. The files are written from Athena's API reference, since there is no
  account here to record them from: the request and answer shapes are AWS's documented ones,
  and what they don't show (the header row, an error's text, bytes while running) is listed
  for the live check. A test marked `#[ignore]` runs the same scenarios against real Athena
  when `DBROVER_TEST_ATHENA_LIVE` names a profile, a region and a workgroup, for the user to
  run by hand; CI never sets it, and nothing reads the machine's AWS files otherwise.
- **Trino: its container, nightly.** At 1.04 GB to download and about a gigabyte of memory,
  Trino is too large for every pull request's Linux check, whose test servers already take
  most of its 30 minutes on a cold cache. It joins `docker-compose.yml` under the `nightly`
  profile, as Cassandra did (N4), and the nightly workflow gains a `trino` job that runs the
  conformance suite and the engine's tests against it: about a minute to pull and start on a
  runner, plus the build. On every pull request, the protocol's handling (headers, `nextUri`,
  errors, retries on 503, cancel) is tested against a small server on `127.0.0.1` that answers
  with JSON taken from the container, so the driver's code is covered without it.
- **Presto and Starburst:** Presto's headers (`X-Presto-…`) are checked against the same small
  server, and Starburst Galaxy's preset in a table test, as C1's presets are. Presto's image
  (1.2 GB) isn't in CI; both are tried by hand, as the demo note lists.

#### Layers

Each layer is one pull request in a stack, useful and tested on its own, with no cloud account.
Athena comes first, then Trino.

- **C3a — Plan:** this section, C3's rows in [Decisions](#decisions) and [Risks](#risks), the
  roadmap's entry in layers, and RS6's entry.
- **C3b — The Trino dialect** (built): `Dialect::Trino` in `dbrover-sql`: double-quoted names and
  backquoted ones for Athena's DDL, Trino's functions for completion, `EXPLAIN` for ⌥⌘E,
  `information_schema` and Trino's `system` catalog hidden unless **System** is ticked, the
  verbs that write, and `sqlparser`'s generic dialect for the syntax check (it has no Trino
  one), with a corpus of Trino's and Athena's statements and the gaps it rejects wrongly.
  **Exit:** the corpus passes or names its gaps; a script with Athena's DDL and Trino's queries
  splits and formats as the engines read them.
  **As built:** every Trino statement of the 70-statement corpus was first run through Trino
  484's own parser. `sqlparser`'s generic dialect rejects three things it accepts: `VALUES 1, 2`
  without parentheses (a new `ParserGap::BareValues`) and `FOR VERSION AS OF` and `FOR
  TIMESTAMP AS OF`; it reads Athena's Hive DDL as it is. A classify corpus
  (`tests/classify/trino.sql`) covers read-only mode: `UNLOAD`, `MSCK REPAIR`, `CALL`, `USE`
  and `SET SESSION` are administration. The object helpers write no Trino DDL (`writes_ddl`).
- **C3c — Athena: settings and queries as jobs** (built): `ConnectionConfig::Athena` and
  `DriverKind::Athena` with the sign-in (C0's AWS profile or default chain), region,
  workgroup (`primary` by default), catalog (`AwsDataCatalog`), database, an output location
  for workgroups without one, an endpoint for the test server, and C0's cost guard; a
  `dbrover-driver-athena` crate on `aws-sdk-athena` (without default features, on ring, as
  DynamoDB's SDK crate is) implementing `JobService`; the engine's connect arm, and the app's
  arms the compiler asks for, with no dialog yet; the replay server.
  **Exit:** replayed, a query is submitted with the workgroup, catalog, database and output
  location, polled, and paged past 1,000 rows without its header row; `NULL` and empty text
  stay apart; a failed query's message reaches the console with its position; cancel stops the
  job by its id; a workgroup without an output location, and a data source without one, is an
  error that says to set one; the settings round-trip through `data_sources.toml`.
  **As built:** paged over three short pages rather than past 1,000 rows, since Athena may end a
  page early and the replay files stay readable; the header row is dropped by PyAthena's rule,
  when the first row equals the column names. `DynamoDbSignIn` became `AwsSignInKind`, shared
  with Athena, and an emulator's sign-in now reads none of the machine's AWS files (an empty
  config in memory), DynamoDB's tests included. A failed job carries a position, and a job's
  page the rows changed, since Athena's `UpdateCount` comes with the result. The dialog's rows,
  the logo (DbRover's own glyph, as DynamoDB's) and the read-only guard (an AWS profile's IAM
  policy, as for DynamoDB) came forward from C3e, as the compiler asked for them.
- **C3d — The Glue Data Catalog in the explorer** (built): catalogs, databases, then tables and views
  (fifty a request, the explorer's filter sent as Athena's expression), then columns, with
  partition keys marked; **Show definition** from `SHOW CREATE TABLE` or `SHOW CREATE VIEW`;
  **Open data** with a `LIMIT`.
  **Exit:** replayed, the conformance walk visits every node of a catalog with two databases, a
  partitioned table and a view; a level of 120 tables pages in three requests; the filter
  reaches Athena as an expression; nothing the explorer does starts a query except
  **Show definition**.
  **As built:** the level pages over three requests of Athena's choosing rather than 120 tables.
  **Show definition** is offered only in the data source's own catalog, which its queries run
  in. **Open data** reads `SELECT * FROM catalog.schema.table LIMIT 1000` for Athena and Trino
  alike (the Trino dialect's `read_all`), since Athena runs a query to its end and bills its
  scan whatever the console reads.
- **C3e — Athena in the data source dialog** (built): **New data source › Amazon Web Services ›
  Amazon Athena**, with **Sign in with** (AWS's default chain or a profile), **Region**,
  **Workgroup**, **Catalog**, **Database** and **Output location**, each taking `${NAME}`
  placeholders; Athena's logo; the MCP server's read-only mode (statements classified, as for
  MotherDuck, with an MCP login being another profile, as for DynamoDB).
  **Exit:** a kittest adds an Athena data source from the menu and it saves as typed; with the
  replay server, it connects and browses.
  **As built:** what was left after C3c: **Amazon Web Services** lists the engines only AWS runs,
  DynamoDB and Athena, above its services, and a new Athena data source shows Athena's defaults
  as hints. The kittest saves; connecting and browsing are the driver's tests, since the replay
  server is the driver crate's test code.
- **C3f — Bytes scanned and the per-query limit** (built): a statement's summary gains its job's last
  progress, shown after each statement and kept in the history; `GetWorkGroup` when connecting;
  the data source's limit as the workgroup's cutoff where it has none, stopping the query at
  the poll that passes it; the limit's field in Athena's dialog (**Stop queries above**), with
  the workgroup's own limit named in its hint once a connection has read it.
  **Exit:** replayed, a finished query shows `1.2 GB scanned`; with a 1 GB limit and a
  workgroup without one, a query whose second poll reports 1.4 GB is stopped by its id and
  fails naming both; with the workgroup's own limit, DbRover stops nothing; the limit
  round-trips as `ask_above_bytes`.
  **As built:** a result cursor says what its statement did once it ended
  (`ResultCursor::progress`), and the console's result line ends `· 2.5 MB read`. The history
  doesn't keep it yet: that needs a new column and the field on every history entry, left for a
  follow-up. Test connection names the workgroup's own limit.
- **C3g — Trino** (built): `ConnectionConfig::Trino` and `DriverKind::Trino` on the shared server
  settings (host, port 8080, user, password, TLS, SSH), with the catalog and schema a console
  starts in and the protocol's spelling (Trino's, or Presto's `X-Presto-…` headers); a
  `dbrover-driver-trino` crate over hyper and rustls, as the Elasticsearch driver's requests
  go: the cursor that follows `nextUri`, the session headers kept between statements (`USE`,
  `SET SESSION`, prepared statements, the transaction's id), cancel by `DELETE`, progress from
  `stats`, `EXPLAIN (TYPE VALIDATE)` as the statement check, errors with their position, and
  the catalog with catalogs on top; the `trino` compose service under the `nightly` profile,
  with its job in `nightly.yml`.
  **Exit:** against the container, nightly: `check_lifecycle`, `check_connect_failure`,
  `walk_catalog`, `check_invalid_path`, `check_execution` (in the `memory` catalog, as Trino
  has no temporary tables) and `check_cancel` (a count over `tpch.sf1000.lineitem`);
  `check_transactions` and `check_describe_table` are skipped and say why (connectors decide
  transactions; no table has a key). On every pull request, against the small server: each
  header's round trip, a 503 retried, Presto's headers, and a result's values in their text form.
  **As built:** the suite ran against Trino 484 locally, the cancel test eight times without a
  flake. `check_validate` is left out too, since the `memory` connector refuses `DELETE`; the
  driver's own test checks statements instead. `nextUri` is followed at the client's own address,
  since a coordinator names itself as it sees itself. A password goes only over HTTPS. The
  dialog's rows, Trino's logo and the read-only guard came forward from C3h. The `trino` service
  mounts only the `memory` and `tpch` catalogs (`docker/trino/`), and is healthy 6 s after
  `docker compose up` on a laptop.
- **C3h — Trino in the data source dialog** (built): a **Trino** data source with **Catalog**,
  **Schema** and **Protocol** (Trino or Presto), Trino's logo, Starburst Galaxy in C1's table
  of services (`*.galaxy.starburst.io`, 443, `verify-full`) and in **Other cloud services**,
  and the MCP server's read-only mode as Athena's.
  **Exit:** a kittest adds a Trino data source and a Starburst Galaxy one, each saving as typed;
  Galaxy's host is recognised.
  **As built:** what was left after C3g: Starburst Galaxy in the table of services
  (`ServiceEngine::Trino`), and the kittests.
- **C3i — Manual and demo note** (built): a page in the manual's Data sources part, **Athena and
  Trino**, and the C3 demo note in the roadmap, with the live checks.

**Exit:** Athena tested with exchanges replayed in CI and tried live by the user (the demo
note's list, and the ignored live test); the conformance suite against Trino's container in the
nightly job; Starburst and Presto tried by hand.

### C4 — BigQuery

Started on 2026-11-08, after C3 and the charts track. Google's warehouse, the first of Google
Cloud's: a driver over BigQuery's REST API, signed in with C0b's Application Default
Credentials, speaking GoogleSQL. BigQuery bills a query by the bytes it scans, and says how
many before it runs (a dry run, free), so C4 is where C0e's byte limit asks *before* a
statement runs instead of stopping it partway, as Athena's had to.

#### What BigQuery does, from its documentation and its emulator

Read from Google's REST reference (`bigquery/v2`) and its pages on running queries, costs and
pricing on 2026-11-08. Nothing below has been tried against BigQuery itself, which needs a
Google Cloud project with billing; the last column is what the community emulator
(`ghcr.io/goccy/bigquery-emulator:0.8.1`) answered on this machine.

| Question | BigQuery | The emulator |
| --- | --- | --- |
| Running a statement | `jobs.insert` (`POST /projects/{project}/jobs`) with `configuration.query` (`query`, `useLegacySql: false`, `defaultDataset`, `maximumBytesBilled`) answers at once with the job; `jobs.get` says where it is (`PENDING`, `RUNNING`, `DONE`, with `status.errorResult` when it failed); `jobs.cancel` asks it to stop. A job id may be chosen by the client, so a retried insert can't run a query twice. `jobs.query` runs short queries without a job, waiting up to `timeoutMs`. | Every job is `DONE` in the answer to its insert: there is no running job to poll, show progress for or cancel. `jobs.cancel` answers with the finished job. |
| Where a job runs | In a location (`US`, `EU`, `europe-west2`, …), inferred from the tables a query reads, or given in `jobReference.location`. Every later call about the job (`jobs.get`, `getQueryResults`, `jobs.cancel`) needs `location=` when it isn't the `US` or `EU` multi-region. | Ignores locations. |
| Results | `jobs.getQueryResults` (`GET /projects/{project}/queries/{job}`), with `maxResults` and `pageToken`; `schema.fields` (name, type, mode `NULLABLE`/`REQUIRED`/`REPEATED`, nested `fields` for a `RECORD`); `rows[].f[].v`, every value a JSON string, `null` for `NULL`, an array as `[{"v": …}]` and a record as `{"f": [...]}`; `numDmlAffectedRows` for `INSERT`, `UPDATE`, `DELETE` and `MERGE`. A `TIMESTAMP` is seconds as a float in text unless `formatOptions.useInt64Timestamp` asks for microseconds. | The same shapes for a query's own arrays and records (and `BYTES` in base64); `TIMESTAMP` as `1767323045.000000`. A table loaded with a `REPEATED` column loses its mode and reads as a JSON string. DML says `statementType: SELECT` and no `numDmlAffectedRows`. |
| What a query read | `statistics.query.totalBytesProcessed` and `totalBytesBilled`, which on-demand pricing bills at about $6.25 a TiB, rounded up to a MB, with 10 MiB at least per table read, and the first TiB of each month free. `LIMIT` doesn't lower it: a `SELECT * … LIMIT 10` is billed for every column it names, whole. | Reports a few bytes for a small table. |
| A dry run | `configuration.dryRun: true` checks the statement and answers with the bytes it would process (`statistics.query.totalBytesProcessed`, and how exact that is in `totalBytesProcessedAccuracy`: `PRECISE`, `UPPER_BOUND` for clustered tables, `LOWER_BOUND` for external tables), without running it, free and outside the slot quota. An invalid statement is an HTTP 400 with the message and its place (`… at [2:23]`). Row-level security makes it say 0 bytes. | `jobs.insert` with a `jobReference` doesn't change data and reports bytes; without one it fails with an internal error. `jobs.query` with `dryRun` *runs the query* and returns its rows. |
| A byte limit | `maximumBytesBilled`: a query whose estimate is above it fails before running, unbilled (`bytesBilledLimitExceeded`, naming the bytes it would need). A clustered table's upper-bound estimate can make a query fail that would have billed less. | Ignored: a query with a limit of 1 byte runs. |
| Errors | `status.errorResult` with a `reason` (`invalidQuery`, `notFound`, `accessDenied`, `bytesBilledLimitExceeded`, `quotaExceeded`, `stopped` for a cancelled job, …) and a message ending `at [line:column]` where it points into the statement. | `reason: jobInternalError` and `[at line:column]`. |
| Catalog | `projects.list` (the projects the sign-in can see; public ones such as `bigquery-public-data` aren't listed), `datasets.list`, `tables.list` (`TABLE`, `VIEW`, `MATERIALIZED_VIEW`, `EXTERNAL`, `SNAPSHOT`), each paged with `pageToken` and `maxResults`; `tables.get` for a table's columns (nested), partitioning, clustering and a view's `view.query`. All are free. `INFORMATION_SCHEMA.TABLES` has a `ddl` column, by query, billed. | All of these, paged; unknown datasets are a 404 `notFound`. |
| Reading a table without a query | `tabledata.list` (`GET …/tables/{table}/data`) pages through a table's rows by `maxResults` and `pageToken`, free, as the console's **Preview** and `bq head` do. Not for views or external tables. | The same. |
| Sessions and transactions | None by default: each job stands alone. `CREATE TEMP TABLE`, variables and `BEGIN TRANSACTION` need a multi-statement script, or a session (`createSession`, then its id in `connectionProperties`). | Runs a script in one job. |
| Checking without running | A dry run, which also gives the bytes. | See above. |
| Sign-in | An OAuth access token as a bearer token: C0b's Application Default Credentials or a service account's key, with the `cloud-platform` scope C0b already asks for. | Takes any token, or none. |
| A local server | None of Google's. The emulator: 93 MB to download (461 MB on disk), for arm64 and amd64, answering 0.35 s after `docker run` on a laptop, with about 80 MB of memory, its data loaded from a YAML file. | |

#### How the pieces fit

- **BigQuery runs on C0's jobs.** `jobs.insert`, `jobs.get`, `jobs.getQueryResults` and
  `jobs.cancel` are `JobService`'s submit, poll, page and cancel, so `Jobs` polls with C0f's
  growing pause and gives the cursor, cancel and progress handles, as Athena's driver does.
  `jobs.query` would save a round trip on short queries, but it waits on the server rather than
  in `Jobs`, and leaves no job to cancel while it waits; it can come later as a fast path. Each
  job's id is DbRover's own (`dbrover_` and a UUID's 32 hexadecimal digits), so a request retried after a
  dropped connection finds the same job; the driver keeps each running job's location to send
  with the calls after it.
- **Its own HTTP client.** Requests go over hyper and rustls with ring, as C0b's sign-in and the
  Trino driver's do, to `https://bigquery.googleapis.com/bigquery/v2/`, or to an endpoint the
  data source names (the emulator, the replay server). No Google SDK, as the cloud track's
  decision on SDKs says. The token comes from C0b's sign-in through the app-wide token cache,
  and goes only over HTTPS or to this machine, as C2 decided for buckets.
- **One dialect, GoogleSQL.** `Dialect::BigQuery` in `dbrover-sql`: names in backquotes, which
  may hold a whole path with dashes (`` `my-project.sales.orders` ``), `#` comments, strings in
  single, double and triple quotes with `r` and `b` prefixes, `sqlparser`'s own `BigQueryDialect`
  for the syntax check, BigQuery's functions for completion, `INFORMATION_SCHEMA` hidden unless
  **System** is ticked, and the verbs that write (DML, DDL, `MERGE`, `EXPORT DATA`, `LOAD DATA`,
  and scripting's `DECLARE`, `SET`, `CALL`, `EXECUTE IMMEDIATE`). There is no `EXPLAIN`: a job's
  plan is in its statistics, so ⌥⌘E isn't offered.
- **Projects on top.** The explorer starts with projects: the data source's own first, then
  any it lists under **Other projects** (for public data such as `bigquery-public-data`, which
  `projects.list` never shows), then the rest of `projects.list`. Under a project come its
  datasets, then tables, views, materialized views and external tables, then columns, with a
  record's fields as its children and partitioning and clustering columns marked. Each level is
  paged, a thousand at a time where BigQuery allows it.
- **Rows as text, as today.** `getQueryResults` answers in JSON, so rows go through
  `ResultCursor::next_page` as text, as Athena's and Trino's do: an array or a record is its
  JSON in one cell, a `TIMESTAMP` is written as BigQuery's console writes it
  (`2026-01-02 03:04:05.000000 UTC`, from `useInt64Timestamp`'s microseconds), `BYTES` stay
  base64, and `NUMERIC` keeps every digit, being text already. See
  [RS6](#rows-and-columnar-batches-in-c4).

#### Rows and columnar batches in C4

BigQuery has a columnar answer: the Storage Read API streams a table, or a finished query's
result table, as Arrow record batches over gRPC. C4 doesn't use it, so RS6 still isn't needed
first, for the reasons C3 gave and two more:

- It is billed apart from the query (about $1.10 a TiB read, after 300 TiB a month free), so
  reading a console's first page through it would cost more than through `getQueryResults`,
  which is free once the query has run.
- It needs gRPC and protocol buffers, a stack DbRover doesn't build yet, for results the
  console reads a page at a time anyway.

The seam stays the cursor: when RS6 adds `next_batch`, BigQuery's cursor can answer it from the
Storage Read API on the job's destination table, for reports and exports of large results. RS6's
entry keeps "before C5 and C6", and names BigQuery's Storage Read API as a later user.

A large result in a report takes neither path. `EXPORT DATA` writes the rows to Cloud Storage as
Parquet, which DuckDB reads in parallel with C2's sign-in, so BigQuery's handoff (RS7g, built on
2026-11-16) needs no gRPC, no protocol buffers and nothing billed apart from the query. Its `uri` holds one wildcard,
so the export is sharded and the run finds the shards by listing the folder it named. The Storage
Read API is reopened only for a user who needs a large result with no bucket to write it to.

#### The dry run, the byte limit and what runs without asking

C0e left the limit (`ask_above_bytes`) waiting for an engine that estimates bytes. BigQuery's
dry run is that estimate, and `maximumBytesBilled` is a limit BigQuery keeps to exactly, so C4
uses both, under the data source's one setting:

- **Before every statement, a dry run.** The engine already asks `Connection::estimate_cost`
  before a statement when the data source's guard is on (C0e); BigQuery's answers with the dry
  run's `totalBytesProcessed`, as `CostEstimate::Bytes`, saying when it is only a lower bound.
  Over the limit, the console asks (**Scan 1.4 GB?**), and Run to file, exports and the MCP
  server refuse, as for DynamoDB's whole-table reads. The dry run is free, takes a round trip
  (about a tenth of a second), and its answer is kept for the statement's text, so the
  statement's own check (below) and the run share one.
- **As the statement is typed, the same dry run.** `Connection::validate` is the dry run, which
  is free and adds nothing to the project's job history: an invalid statement is underlined
  where BigQuery points, as on PostgreSQL. A statement it accepts shows what it would scan
  under the editor (**This statement will scan 1.4 GB**), as BigQuery's own console does, so
  the cost is in sight before anything runs.
- **`maximumBytesBilled` from the limit.** Every job DbRover sends carries the data source's
  limit as `maximumBytesBilled`, so a statement the dry run underestimated still can't bill
  more than the limit: BigQuery refuses it unbilled, and DbRover says so with the bytes it
  needed. A statement the user lets through (**Scan anyway**) runs without it, since the user
  has seen and accepted the estimate; the engine tells the connection so before running it.
  A data source with no limit sends none, and still shows each estimate.
- **After it runs, what it scanned.** The result line ends `· 1.4 GB read`, from the job's
  `totalBytesProcessed`, as C3f's does for Athena, and the progress line shows it while the
  job runs. What BigQuery bills can be a little more (its 10 MiB minimum per table); the
  manual says so rather than adding a second number to the line.
- **What DbRover runs by itself scans nothing.** The explorer reads BigQuery's catalog API,
  which is free. **Open data** on a table reads its rows with `tabledata.list`, free, rather
  than a `SELECT … LIMIT`, which BigQuery bills whole: the console's statement is still
  ``SELECT * FROM `p.d.t` LIMIT 1000``, so it can be edited and rerun, but the driver
  recognises that exact shape on a table and answers it from `tabledata.list`, and its dry run
  says 0 bytes. A view, a materialized view or an external table is a query, held by the limit
  like any other. **Show definition** of a view is `tables.get`'s `view.query`, free; of a table,
  a `CREATE TABLE` DbRover writes from `tables.get` (columns, partitioning, clustering), free too
  (planned as a query of `INFORMATION_SCHEMA.TABLES.ddl`, billed; see C4d's notes).
- **A default limit.** A new BigQuery data source starts with **Ask above** at 1 GB, about
  $0.006 at on-demand prices, so a first `SELECT *` on a large public table asks. The user can
  clear it.

#### Testing without an account

- **Exchanges written from the REST reference, replayed on `127.0.0.1`.** As for Athena: a test
  server answers the driver's requests from files of exchanges, each a request (method, path,
  the query's parameters and the parts of its JSON body that matter) and the answer, in order.
  The data source points at it as its endpoint and signs in with C0b's stand-in token
  endpoint. The files are written from Google's REST reference, since there is no account to
  record from; what the reference doesn't show (an error's exact text, `totalBytesProcessed`
  while running, whether `bytesBilledLimitExceeded` comes at insert or at the first poll) is
  listed in the README beside them for the live check. These run on every pull request.
- **The emulator, nightly, for what it gets right.** It is cheap (93 MB, ready in under a
  second, 80 MB of memory), but differs from BigQuery where C4 matters most: it runs a
  `jobs.query` dry run for real, ignores `maximumBytesBilled`, finishes every job inside its
  insert (so polling, progress and cancel can't be tried), reports DML as a `SELECT` with no
  row count, and words its errors differently. So it isn't the proof of the driver, and it
  doesn't run on pull requests: it joins `docker-compose.yml` under the `nightly` profile,
  with its data in `docker/bigquery/data.yaml`, and the nightly `trino` job becomes a
  `warehouses` job that also runs the BigQuery driver's tests against it:
  `check_lifecycle`, `walk_catalog`, `check_children_pages`, `check_invalid_path` and a
  query paged over several pages. That adds about 10 seconds to pull and start, and the
  driver crate's build (a minute or two on main's cache), to a job that already builds the
  engine; no new job and no new cold build. `check_execution`, `check_transactions`,
  `check_validate` and `check_cancel` are skipped and say why (no row counts, no
  transactions outside a script, a dry run that runs, no running job).
- **A live test the user runs.** An `#[ignore]`d test runs the replayed scenarios' checks
  against BigQuery when `DBROVER_TEST_BIGQUERY_LIVE` names a project (and optionally a
  credentials file), signing in with that machine's ADC, over a public dataset so it costs
  little; CI never sets it, and nothing reads the machine's Google files otherwise.
- **Sign-in:** C0b's stand-ins (a token endpoint on `127.0.0.1` and credentials files the tests
  write), never the machine's own `~/.config/gcloud`.

#### Layers

Each layer is one pull request in a stack, useful and tested on its own, with no cloud account.

- **C4a — Plan** (built): this section, C4's rows in [Decisions](#decisions) and
  [Risks](#risks), and the roadmap's entry in layers.
- **C4b — The GoogleSQL dialect** (built): `Dialect::BigQuery` in `dbrover-sql`: backquoted names and
  paths with dashes, `#` comments, triple-quoted, raw and bytes strings, `sqlparser`'s
  `BigQueryDialect` for the syntax check, BigQuery's functions for completion, no `EXPLAIN`,
  `INFORMATION_SCHEMA` hidden, the verbs that write and scripting's administration verbs, with
  a corpus of BigQuery's statements and the gaps `sqlparser` rejects wrongly.
  **Exit:** the corpus passes or names its gaps; a script with GoogleSQL's strings, comments
  and backquoted paths splits and formats as BigQuery reads it; read-only mode classifies the
  classify corpus.
  **As built:** 248 functions for completion. `sqlparser`'s gaps, each named in the corpus:
  the `SAFE.` prefix on a function, a function taking a `TABLE` or `MODEL` as its argument, set
  operations by name with a mode (`FULL UNION ALL BY NAME`, `CORRESPONDING`), `MATCH_RECOGNIZE`,
  and `<<` and `>>`. The formatter keeps `* EXCEPT (…)` together, and quoting a name for
  BigQuery uses backquotes.
- **C4c — BigQuery: settings and queries as jobs** (built): `ConnectionConfig::BigQuery` and
  `DriverKind::BigQuery` with the sign-in (ADC or a credentials file, C0b), the project jobs run
  and are billed in, a default dataset, a location, other projects to show, an endpoint for the
  emulator and the replay server, and C0's cost guard (1 GB by default); a
  `dbrover-driver-bigquery` crate implementing `JobService` over its own HTTP client; values as
  text; the engine's connect arm, and the app's arms the compiler asks for; the replay server.
  **Exit:** replayed, a query is inserted with DbRover's job id, the default dataset and
  `useLegacySql: false`, polled through `RUNNING` to `DONE` in a location other than the US, and
  paged over three pages; `NULL` and empty text stay apart; an array, a record, a `TIMESTAMP`,
  `NUMERIC` and `BYTES` read as the console shows them; an `UPDATE` says how many rows it
  changed; a failed job's message reaches the console with its position; cancel calls
  `jobs.cancel` by id and location; the settings round-trip through `data_sources.toml`.
  **As built:** C2's `GcsSignIn` became `GoogleCloudSignIn`, shared by buckets and BigQuery, with
  a third way, **Emulator**, that sends no token. The project is written `project_id` in
  `data_sources.toml`, since `project` is the data source's own key. The token cache moved into
  `dbrover-cloud` (`GoogleSignIn::cached_token`), where DuckDB's Google buckets use it too. Values
  come as `formatOptions.useInt64Timestamp`, so a `TIMESTAMP` is exact to the microsecond. The
  dialog's rows, the Emulator sign-in and **Ask above** came forward from C4g, so the driver
  could be tried in the app; with BigQuery in it, the **New data source** menu grew past what a
  900-point window shows, so the engines only one cloud runs (DynamoDB, Athena, BigQuery) are
  now only in that cloud's submenu. `live_bigquery`, ignored, runs the driver's checks against
  BigQuery when the user sets `DBROVER_TEST_BIGQUERY_LIVE`.
- **C4d — Projects, datasets and tables in the explorer** (built): the levels above, paged; columns with
  nested fields, partitioning and clustering marked; **Show definition**; the emulator in the
  nightly job.
  **Exit:** replayed, the conformance walk visits two projects (one from **Other projects**),
  a dataset with a partitioned table, a view and a record column; a level of datasets pages
  in three requests; nothing the explorer does starts a job except a table's **Show
  definition**. Nightly, the checks above pass against the emulator.
  **As built:** nothing the explorer does starts a job: a table's **Show definition** is a
  `CREATE TABLE` written from `tables.get`, with its columns, `PARTITION BY` (a date column, a
  truncated timestamp, `_PARTITIONDATE` or `RANGE_BUCKET`) and `CLUSTER BY`, leaving out its
  options and descriptions, where `INFORMATION_SCHEMA` would have cost a 10 MiB query. A
  record's fields are columns of their own, named `address.city`, rather than nodes under the
  record. The emulator runs in the nightly job beside Trino, the job renamed `warehouses`; it
  ignores `maxResults`, so paging is the replayed exchanges' to prove, and it loses a column's
  `REPEATED` mode when it loads one from YAML, so arrays are tried in queries.
- **C4e — The dry run and the byte limit** (built): `estimate_cost` and `validate` from one dry run,
  kept for the statement's text; `maximumBytesBilled` from the limit on every job, and none on
  one the user let through (a new `Connection` call the engine makes before it); the estimate
  under the editor; `· … read` after each statement.
  **Exit:** replayed, a statement estimated at 1.4 GB with a 1 GB limit is held and its
  question says 1.4 GB; **Scan anyway** sends it without `maximumBytesBilled`; one estimated
  under the limit is sent with it; a `bytesBilledLimitExceeded` failure says what it needed;
  an invalid statement is underlined at BigQuery's `[line:column]`; a lower-bound estimate says
  so; a kittest shows **This statement will scan 1.4 GB** under the editor.
  **As built:** an estimate is a `ScanEstimate` (bytes, and whether they are a lower bound), and
  a statement check that passes carries it, so the editor's check and the cost guard share one
  dry run; the driver also keeps the last 16 answers by statement text. The estimate is in the
  console's toolbar, **Will scan 1.4 GB**, rather than a line under the editor. The engine calls
  `Connection::allow_next_past_limit` before a statement the user let through, and drivers
  without a limit of their own ignore it. A job refused for its limit says which limit stopped
  it, that BigQuery didn't bill it, and that its 10 MiB minimum per table can bill more than the
  dry run said. `· … read` after a statement is the job's
  `totalBytesProcessed`.
- **C4f — Open data for free** (built): the driver answers ``SELECT * FROM `p.d.t` LIMIT n`` on a
  table from `tabledata.list`, with its columns from `tables.get`, and estimates it at 0 bytes;
  any other statement, a view or an external table is a query.
  **Exit:** replayed, **Open data** on a table sends no job and reads two pages of
  `tabledata.list`; on a view it runs a query; a `WHERE` or an `ORDER BY` makes it a query.
  **As built:** the statement is recognised in any case, with or without its semicolon, with
  backslash escapes in the path; `tables.get` decides whether the name is a table. The rows are
  BigQuery's first in storage order. The emulator test reads a table this way too.
- **C4g — BigQuery in the data source dialog** (built): **New data source › Google Cloud › BigQuery**,
  with **Sign in with** (Application Default Credentials or a credentials file), **Project**,
  **Dataset**, **Location**, **Other projects** and **Ask above**, each taking `${NAME}`
  placeholders; BigQuery's logo; the MCP server's read-only mode (statements classified, an
  MCP login being another credentials file).
  **Exit:** a kittest adds a BigQuery data source from the menu and it saves as typed, with
  1 GB as its limit.
  **As built:** what was left after C4c: the **MCP credentials file**, the row the dialog shows
  as **MCP profile** for DynamoDB and Athena, and the kittest.
- **C4h — Manual and demo note** (built): a page in the manual's Data sources part,
  **BigQuery**, and the C4 demo note in the roadmap, with the live checks. The manual's other
  pages now send DynamoDB and Athena to **Amazon Web Services** in the menu, and the website
  lists BigQuery.

**Exit:** BigQuery tested with exchanges replayed in CI and against the emulator nightly, and
tried live by the user (the demo note's list, and the ignored live test): a query over a
public dataset shows its estimate as it is typed, asks above the limit, and shows what it
billed.

### C5 — Snowflake

Started on 2026-11-23, after the reports track's RS9 and C4. Snowflake's own warehouse, on all
three clouds and tied to none of their sign-ins: a driver over its SQL API, signed in with a
key pair (a JWT DbRover signs) or a token Snowflake issued, speaking Snowflake's SQL. Snowflake
bills the time a warehouse runs, not the bytes a statement reads, so C5 is where C0's cost
guard gains the time budget C0 left for it.

#### What Snowflake does, from its documentation

Read from Snowflake's SQL API pages (`developer-guide/sql-api`: authenticating, submitting
requests, handling responses and errors, cancelling, multiple statements, transactions, the
reference), its key-pair, account-identifier and programmatic-access-token pages, the `SHOW`
and `EXPLAIN` references, the parameters reference and its pages on warehouses and compute
costs, on 2026-11-23. Nothing below has been tried against Snowflake itself, which needs an
account; there is no emulator of the SQL API to try it against either (see
[Testing without an account](#testing-c5-without-an-account)).

| Question | Snowflake's SQL API |
| --- | --- |
| Where it answers | `https://<account>.snowflakecomputing.com/api/v2/statements` (`.cn` in China), where `<account>` is the account identifier: `myorg-myaccount` (the preferred form, an organisation and an account name), or a locator with its region (`xy12345.us-east-2.aws`; none for US West). Private connectivity has its own host names. |
| Running a statement | `POST /api/v2/statements` with `statement`, `timeout` (seconds; `0` is the maximum, 604,800), `warehouse`, `role`, `database`, `schema` (each case-sensitive, each the user's default when left out) and `parameters` (only these: `query_tag`, `multi_statement_count`, `timezone`, `rows_per_resultset`, `use_cached_result`, `client_result_chunk_size` and the output formats of binary values, dates, times and timestamps). Query parameters: `requestId` (a UUID), `retry=true` to resubmit it ("Snowflake does not execute the statement again if the statement has already been executed successfully"), and `async=true` to answer at once. Without `async`, the request waits up to 45 seconds and answers with the result, or with a status after that. `Accept`, `Content-Type` and a `User-Agent` of the form `name/version` are required. |
| Where a statement is | `GET /api/v2/statements/{statementHandle}`: 202 (or 429) with a status (`code` `333334`, *Asynchronous execution in progress*) while it runs, 200 with its result once done, 422 with `code`, `message`, `sqlState` and the handle when it failed, 408 when it ran past its `timeout` and Snowflake cancelled it. |
| Cancelling | `POST /api/v2/statements/{statementHandle}/cancel`: 200 with `code` `000604`, `sqlState` `57014`, *SQL execution canceled*; 422 with `000709` when the handle is unknown. |
| Results | A result set: `resultSetMetaData` (`numRows`, `format` `jsonv2`, `rowType` with each column's `name`, `type`, `precision`, `scale`, `length`, `nullable`, and `partitionInfo`, each partition's `rowCount` and sizes) and `data`, an array of rows, each value a JSON string "regardless of the Snowflake data type", `null` for `NULL`. Partition 0 comes with the answer; partition *n* is `GET …/{statementHandle}?partition=n`, which answers with `data` alone, gzip-compressed (`Content-Encoding: gzip`). `stats` holds `numRowsInserted`, `numRowsUpdated`, `numRowsDeleted` and `numDuplicateRowsUpdated` after DML. |
| Values as text | `NUMBER` in decimal, every digit kept; `FLOAT` as a number; `BOOLEAN` `true`/`false`; `BINARY` in hexadecimal; `DATE` as days since 1970-01-01 (`18262`); `TIME`, `TIMESTAMP_NTZ` and `TIMESTAMP_LTZ` as seconds since the epoch with nine decimals; `TIMESTAMP_TZ` the same, a space, and the offset in minutes plus 1,440 (`1616173619.000000000 1500`). `VARIANT`, `OBJECT`, `ARRAY`, `GEOGRAPHY` and `VECTOR` aren't described; they are JSON text in Snowflake's other clients. |
| Arrow | **None through the SQL API.** Its `format` is `jsonv2` and a request's own `format` is ignored. Arrow result chunks are what Snowflake's own connectors read, over their private protocol (`/session/v1/login-request`, `/queries/v1/query-request`, chunks fetched from the cloud's storage), which Snowflake doesn't document. |
| Sessions and transactions | None between requests: each carries its own warehouse, role, database and schema. `USE`, `ALTER SESSION`, session variables, temporary tables and `BEGIN`/`COMMIT`/`ROLLBACK` work only inside one request of several statements (`multi_statement_count`), which takes no bound values. `PUT` and `GET` aren't supported at all. |
| Errors | `code` (Snowflake's own, as text), `sqlState` and `message`; a statement Snowflake couldn't read says where: `SQL compilation error: error line 1 at position 7\ninvalid identifier 'AFAF'`. 429, 503 and 504 are to be retried with a growing, jittered pause; 500 and 502 by resubmitting with the same `requestId` and `retry=true`. |
| Sign-in | A bearer token in `Authorization`, with `X-Snowflake-Authorization-Token-Type` saying which (optional; Snowflake guesses otherwise): `KEYPAIR_JWT`, a JWT signed with RS256 by the user's RSA key (2,048 bits at least), whose `iss` is `ACCOUNT.USER.SHA256:<fingerprint>` (the SHA-256 of the public key's DER `SubjectPublicKeyInfo`, in base64), `sub` `ACCOUNT.USER`, upper case, the account without its region, and which expires within an hour of `iat`; `OAUTH`, an OAuth access token (Snowflake OAuth or an external identity provider's); `PROGRAMMATIC_ACCESS_TOKEN`, a token the user or an administrator generated in Snowflake (15 days by default, a year at most; a network policy is required unless an authentication policy says otherwise). Private keys may be encrypted with a passphrase, which Snowflake recommends, with AES-256 rather than DES3. |
| What runs without a warehouse | `SHOW DATABASES`, `SCHEMAS`, `OBJECTS`, `TABLES`, `VIEWS`, `STAGES`, `COLUMNS` and `WAREHOUSES`: each "doesn't require a running warehouse to execute", and "no charges apply". `EXPLAIN` "does not require a running warehouse", though compiling consumes cloud services credits. Queries and DML need one, which resumes on its own (`AUTO_RESUME`, on by default) when a statement needs it. |
| What a statement costs | The warehouse's time while it runs, in credits by its size (X-Small 1 credit an hour, Small 2, doubling to 6X-Large's 512), billed by the second with a minute at least each time the warehouse starts or resumes; it suspends after its `AUTO_SUSPEND` idle time. Several statements on one warehouse share its time. Cloud services (compiling, `SHOW`) are billed only past 10 % of the day's warehouse credits. A credit's price depends on the edition and region. |
| Time limits | `STATEMENT_TIMEOUT_IN_SECONDS`, two days by default and seven at most, on the account, user, session or warehouse; set on both a session and its warehouse, the lowest non-zero one wins. A request's `timeout` replaces the default; how it meets a warehouse's own limit isn't documented. `STATEMENT_QUEUED_TIMEOUT_IN_SECONDS` limits waiting in the warehouse's queue (none by default). |
| Catalog | `SHOW` commands, free: databases, then schemas, then `OBJECTS` (tables and views, with `kind`, rows and bytes), `VIEWS` (with the view's `text`), `STAGES` and `COLUMNS` (each column's type as JSON: `{"type":"FIXED","precision":38,"scale":0,"nullable":true}`). Each pages with `LIMIT n FROM 'name'`, in name order, at most 10,000 rows at once (`SHOW STAGES` and `SHOW COLUMNS` take no `LIMIT` and answer 10,000 at most). |
| A local server | None of Snowflake's. `fakesnow` (Apache-2.0) runs a server, but for the connectors' private protocol only: its routes are `/session/v1/login-request` and `/queries/v1/query-request`, answering with Arrow, and none of `/api/v2/`. |

#### How the pieces fit

- **Snowflake runs on C0's jobs.** `POST …/statements?async=true`, `GET …/{handle}`, a
  partition's `GET` and `…/cancel` are `JobService`'s submit, poll, page and cancel, so `Jobs`
  polls with C0f's growing pause and gives the cursor, cancel and progress handles. A
  statement that finishes inside 45 seconds could come back without polling, but the request
  would wait on the server and leave nothing to cancel meanwhile, as BigQuery's `jobs.query`
  would; `async=true` it is. Each request's `requestId` is DbRover's own UUID, so a submit that
  lost its answer is sent again with `retry=true` and never runs twice. The poll that finds
  the statement done keeps its first partition and its columns, so the cursor's first page
  needs no further request; later pages are the partitions, by their index, decompressed.
- **Its own HTTP client,** `dbrover-cloud`'s, as BigQuery's: hyper and rustls with ring, no
  Snowflake SDK (there is none in Rust) and no ODBC or JDBC. `Https` gains a request with
  headers of the caller's choosing, for the token type and the `User-Agent`
  (`DbRover/<version>`). A token goes only over HTTPS or to this machine, as for every
  provider.
- **Sign-in in `dbrover-cloud`,** a `snowflake` module beside `google` and `entra`:
  - *Key pair:* the data source names a private key file (PKCS #8 PEM, as Snowflake's guide
    writes it, or a PKCS #1 `RSA PRIVATE KEY`); an encrypted key's passphrase is a secret in
    the keychain, kept as the data source's password is. The key is read when connecting, the
    fingerprint taken from its public half, and each JWT signed by ring (as C0b's service
    accounts are) for an hour, and replaced through C0b's `TokenCache` five minutes before it
    expires. Encrypted keys are decrypted by `pkcs8`'s PBES2 (AES with PBKDF2 or scrypt),
    which russh already builds; a DES3 key is refused with the command that re-encrypts it.
  - *Programmatic access token:* a secret in the keychain, or W9's password command, sent as
    it is.
  - *OAuth:* an access token printed by W9's password command (an identity provider's CLI, a
    script), fetched on every connection as C0d fetches cloud tokens. A browser sign-in
    (Snowflake OAuth's authorization code with PKCE on a loopback redirect) isn't in C5.
- **One dialect.** `Dialect::Snowflake` in `dbrover-sql`: double-quoted names, unquoted ones
  folded to upper case (so quoting for Snowflake leaves `ORDERS` bare and quotes `orders`),
  `$$…$$` strings, `//` comments beside `--` and `/* */`, `sqlparser`'s own
  `SnowflakeDialect` for the syntax check, Snowflake's functions for completion, `EXPLAIN` for
  ⌥⌘E (no warehouse needed), `INFORMATION_SCHEMA` hidden unless **System** is ticked, and the
  verbs that write (DML, DDL, `MERGE`, `COPY INTO`, `PUT`, `GET`, `REMOVE`, `UNDROP`,
  `GRANT`, `REVOKE`, `CALL`, `EXECUTE IMMEDIATE`) and administration (`USE`, `ALTER SESSION`,
  `ALTER WAREHOUSE`).
- **A console's context is DbRover's to keep.** The SQL API keeps no session, so a
  connection holds the warehouse, role, database and schema it sends with every statement,
  starting from the data source's. A console's `USE WAREHOUSE`, `USE ROLE`, `USE DATABASE`,
  `USE SCHEMA` and `USE db.schema` change that connection's context without a request, and
  answer with what the console's later statements will use: this is the warehouse and role per
  console the sketch asked for, each console its own, as Trino's session headers are. A name in
  a `USE` is folded as Snowflake folds it; a name that doesn't exist fails on the next
  statement with Snowflake's own error. `BEGIN`, `COMMIT`, `ROLLBACK`, `ALTER SESSION`,
  `SET` and `CREATE TEMPORARY TABLE` are sent as they are and fail with Snowflake's error, to
  which DbRover adds what it means: the SQL API keeps nothing between statements.
- **Databases on top.** The explorer starts with the databases `SHOW DATABASES` lists (shares
  and applications among them, marked by `kind`), then schemas, then tables (marked transient,
  dynamic, Iceberg or external where `SHOW OBJECTS` says so), views and materialized views,
  then stages, then columns with their types. Every level is a `SHOW`, a thousand at a time
  with `LIMIT 1000 FROM '<last name>'`, the filter sent as `LIKE`. **Found on the server** is
  `SHOW OBJECTS LIKE … IN ACCOUNT LIMIT 100`. None of it needs a warehouse.
- **Rows as text, as today.** The SQL API answers only in JSON, so rows go through
  `ResultCursor::next_page` as text, as BigQuery's do: `NUMBER` keeps every digit, a `DATE`,
  `TIME` or timestamp is written as Snowflake's console writes it (`2026-01-02 03:04:05.000`,
  with the column's scale), a `TIMESTAMP_TZ` with its offset, a `TIMESTAMP_LTZ` in UTC (the
  session's time zone is Snowflake's to apply and the API keeps none), `BINARY` in hexadecimal,
  and `VARIANT`, `OBJECT` and `ARRAY` as their JSON. See
  [Rows and columnar batches in C5](#rows-and-columnar-batches-in-c5).

#### Rows and columnar batches in C5

RS6 was placed before C5 and C6 because "their services answer in Arrow", and RS6's plan,
ADR 0007 and [Reports at scale](reports-at-scale.md)'s table named Snowflake's Arrow result
chunks. Snowflake's documentation says otherwise for the API C5 uses: the SQL API answers in
JSON, "encoded in JSON expressed as strings, regardless of the Snowflake data type", and
ignores a request for another format. Its Arrow chunks belong to the connectors' private
protocol, which the track's decision on protocols (their documented HTTPS APIs) rules out, and
which could change under DbRover without notice. So:

- C5's cursor answers `next_page` only; RS6's `batches` stays `None` for Snowflake, and a
  report loads Snowflake's rows as text, as it does BigQuery's and Athena's.
- A large result reaches a report through RS7's handoff instead: Snowflake unloads it as
  Parquet with `COPY INTO '<bucket folder>' FROM (<query>)`, which DuckDB reads in parallel
  with C2's sign-in, as BigQuery's `EXPORT DATA` and Athena's `UNLOAD` do. Snowflake can only
  write to a bucket through a storage integration (an account object an administrator creates,
  holding Snowflake's own access to it), so the data source names one. This is the
  `COPY INTO` [RS7's remaining gaps](reports-at-scale.md#rs7s-remaining-gaps) left to C5.
- If a user needs Arrow from Snowflake without a bucket, the private protocol is the only way,
  and is reopened as a decision of its own rather than built in C5.

#### Warehouse time and the time limit

C0 left a time budget for Snowflake and Databricks, which bill by time and "have their own
statement timeouts to set". C5 settles what the cost guard means on Snowflake:

- **The limit is time, and Snowflake keeps it.** A Snowflake data source has **Stop
  statements after** (`stop_after_seconds` in `data_sources.toml`, in the cost guard beside
  `ask_above_bytes`), sent with every statement as the request's `timeout`. Snowflake cancels
  a statement past it and answers 408; DbRover says which limit stopped it, that the warehouse
  was billed until then, and where to raise it. A warehouse's own lower
  `STATEMENT_TIMEOUT_IN_SECONDS` still wins, as Snowflake's rule for sessions and warehouses
  says; whether a request's `timeout` can go past a warehouse's is to be seen live. A new
  Snowflake data source starts at 10 minutes, which bounds a forgotten statement at a sixth of
  an hour of its warehouse (a sixth of a credit on an X-Small, 21 on a 4X-Large). Cleared, it
  sends no `timeout`, and Snowflake's own limit applies (two days unless an administrator set
  less).
- **Nothing asks before a statement runs.** Snowflake can't say how long a statement will run.
  `EXPLAIN`'s `bytesAssigned` bounds what it may read, without a warehouse, but bytes aren't
  what Snowflake bills, and each `EXPLAIN` is a compile billed as cloud services past the
  day's 10 %; a question built on it would ask about the wrong number at a price. So
  `estimate_cost` answers `None`, **Ask above** has no field for Snowflake, and the byte limit
  a data source file might hold is ignored on it. For the same reason a statement isn't checked
  with `EXPLAIN` as it is typed: `validate` answers `None` and the syntax check alone runs, as
  on Athena. Both are [open questions](#c5s-open-questions).
- **What DbRover runs by itself needs no warehouse.** The explorer, **Show definition**,
  **Found on the server** and Test connection are `SHOW` commands, which Snowflake doesn't
  bill: browsing never resumes a suspended warehouse. **Show definition** of a view is its
  `text` from `SHOW VIEWS`; of a table, a `CREATE TABLE` DbRover writes from `SHOW COLUMNS`
  (columns, types, `NOT NULL`, defaults, and `CLUSTER BY` from `SHOW OBJECTS`), rather than
  `GET_DDL`, a function in a `SELECT` whose page doesn't say whether it needs a warehouse.
  **Open data** runs `SELECT * FROM "DB"."SCHEMA"."T" LIMIT 1000`, which resumes the warehouse
  as Snowflake's own preview does, and is billed its minute; the manual says so.
- **The warehouse in sight.** Test connection runs `SHOW WAREHOUSES LIKE '<warehouse>'` and
  names the warehouse, its size and whether it is suspended (*warehouse ANALYTICS_WH, X-Small,
  suspended*), and its own statement limit when it has one, as Athena's names its
  workgroup's. Every statement carries `query_tag` `DbRover`, so an administrator finds
  DbRover's in `QUERY_HISTORY`.
- **After it runs, what it took.** The result line shows the elapsed time as for every engine;
  Snowflake's SQL API reports no bytes or credits for a statement, so nothing is added to it.

#### Testing C5 without an account

- **Exchanges written from the SQL API's reference, replayed on `127.0.0.1`.** As for
  BigQuery: a test server answers the driver's requests from files of exchanges (method, path,
  query parameters, the parts of the JSON body that matter, the status and the answer), in
  order, checks the headers that matter (the token type and the `User-Agent`), stands in a
  remembered `requestId` and statement handle for `{request}` and `{handle}`, and gzips an
  answer marked so, as Snowflake's later partitions come. The data source points at it as its
  endpoint and signs in with a key the tests hold (`dbrover-cloud`'s test key), whose JWT the
  server checks against the public half. The files are written from Snowflake's reference,
  since there is no account to record from; what it doesn't show (a timeout's `code` and
  message, `VARIANT`'s and `GEOGRAPHY`'s text, how `timeout` meets a warehouse's limit, the
  exact text of a refused token) is listed in the README beside them for the live check.
  These run on every pull request.
- **No emulator, nightly or otherwise.** `fakesnow` serves the connectors' private protocol
  and none of the SQL API, so it can't stand in for it (its routes read on 2026-11-23); no
  other emulator exists. Nothing joins `docker-compose.yml` or the nightly job.
- **A live test the user runs.** An `#[ignore]`d test runs the replayed scenarios' checks
  against Snowflake when `DBROVER_TEST_SNOWFLAKE_LIVE` names an account, a user, a key file and
  a warehouse, over `SNOWFLAKE_SAMPLE_DATA` (shared with every account) and an X-Small
  warehouse, so it costs a few credit-minutes; CI never sets it. A trial account (30 days,
  with credits) is enough.
- **Sign-in:** keys the tests write or hold, never `~/.snowflake` or a key file of the
  machine's.

#### Layers

Each layer is one pull request in a stack, useful and tested on its own, with no Snowflake
account.

- **C5a — Plan:** this section, C5's rows in [Decisions](#decisions) and [Risks](#risks), and
  the roadmap's entry in layers.
- **C5b — The Snowflake dialect** (built): `Dialect::Snowflake` in `dbrover-sql`: double-quoted names
  and upper-case folding, `$$` strings, `//` comments, `sqlparser`'s `SnowflakeDialect` for the
  syntax check, Snowflake's functions for completion, `EXPLAIN`, `INFORMATION_SCHEMA` hidden,
  the verbs that write and administration's, with a corpus of Snowflake's statements and the
  gaps `sqlparser` rejects wrongly, and a classify corpus for read-only mode.
  **Exit:** the corpus passes or names its gaps; a script with `$$` bodies, `//` comments and
  quoted and unquoted names splits and formats as Snowflake reads it; read-only mode classifies
  the classify corpus.
  **As built:** 351 functions for completion. `sqlparser` 0.63's `SnowflakeDialect` reads
  almost every query and change in the corpus (`QUALIFY`, `LATERAL FLATTEN`, paths and `[]` on
  `VARIANT`, `::`, `SAMPLE`, `AT(…)`, `CHANGES`, `MATCH_RECOGNIZE`, `PIVOT` with `ANY`,
  `ASOF JOIN`, `CONNECT BY`, lambdas, multi-table `INSERT`); its gaps in the statements DbRover
  checks, each named in the corpus: an anonymous procedure (`WITH p AS PROCEDURE … CALL p()`),
  an object of a row's columns (`{*}`, `{t.*}`), and `DIRECTED` joins. Among the statements
  the check leaves alone, it can't read `CREATE STREAM`, `TASK`, `PIPE`, `SEQUENCE`,
  `FUNCTION` and `PROCEDURE`, `ALTER WAREHOUSE` and `ALTER TASK`, `UNDROP`, `GET`, `PUT` with
  an unquoted `file://` path, `UNSET`, `BEGIN NAME`, `DESCRIBE FILE FORMAT`, `MERGE … UPDATE
  ALL BY NAME`, and Snowflake Scripting's blocks once they hold `LET`, `IF`, `FOR` or a
  `DECLARE` section; read-only mode refuses each as a statement it can't classify, which the
  classify corpus names. Differences from the plan: `Quoting` (in `dbrover-core`) gains
  `bare_names`, so that a name is left bare on Snowflake only when it is uppercase and not
  one of Snowflake's reserved words; the classifier keeps its own classes, so `GRANT`,
  `REVOKE`, `CALL`, `EXECUTE IMMEDIATE`, `EXECUTE TASK`, `PUT`, `REMOVE` and `COPY INTO
  @stage` are administration, `COPY INTO <table>` a write and `LIST` a read; `DESCRIBE VIEW`,
  `STAGE`, `WAREHOUSE` and the other one-word kinds, and `EXPLAIN USING JSON`, are read as
  `DESCRIBE TABLE` and `EXPLAIN` to be classified; a `//` straight after `:` is a URL's, not a
  comment (`PUT file:///tmp/a.csv @stage`); and the object helpers write no Snowflake DDL in
  C5, as for BigQuery.
- **C5c — Snowflake's sign-in** (built): the `snowflake` module in `dbrover-cloud`: a key (PKCS #8,
  encrypted or not, or PKCS #1) read and its fingerprint taken, a JWT signed with RS256 and
  kept in a `TokenCache`, and the three kinds of token with their token-type header.
  **Exit:** a JWT for a fixed key, account, user and time verifies against the key's public
  half and carries the documented claims (account without its region, upper case, an hour's
  lifetime); the fingerprint is the one `openssl` gives for the test key; an encrypted key
  signs with its passphrase; a wrong passphrase, a DES3 key, a key that isn't RSA and a file
  that isn't a key are errors that say what to do; a JWT is reused until five minutes before it
  expires; no type that holds a key or token prints it.
  **As built:** `KeyPair` reads PKCS #8 (plain, or encrypted with AES under PBKDF2 or scrypt)
  and PKCS #1, refusing OpenSSL's traditional encryption and DES3 with the command that
  re-encrypts the key; ring gives the public half as PKCS #1, so DbRover wraps it in the
  `SubjectPublicKeyInfo` Snowflake fingerprints. `KeyPairSignIn` keeps its JWTs in a
  `TokenCache`, and `SnowflakeSignIn` hands out the bearer token and its `TokenType` for the
  header. The test keys, and the `openssl` commands that made them and their fingerprint, are
  in `crates/dbrover-cloud/testdata/snowflake/`.
- **C5d — Snowflake: settings and statements as jobs** (built): `ConnectionConfig::Snowflake` and
  `DriverKind::Snowflake` with the account, user, sign-in, warehouse, role, database, schema,
  an endpoint for the replay server, and C0's cost guard; a `dbrover-driver-snowflake` crate
  implementing `JobService` over `dbrover-cloud`'s client: `async=true` with DbRover's
  `requestId`, the poll's statuses, partitions decompressed, cancel, retries, values as text,
  DML's row counts, the connection's context and `USE`; the engine's connect arm and the app's
  arms the compiler asks for; the replay server.
  **Exit:** replayed, a statement is submitted with the context, `query_tag` and DbRover's
  `requestId`, polled through 202 to 200, and paged over three partitions, the last two
  gzipped; `NULL` and empty text stay apart; a `NUMBER(38,0)` beyond 2⁶³, a `DATE`, a `TIME`,
  each timestamp, `BINARY` and a `VARIANT` read as Snowflake's console shows them; an `UPDATE`
  says how many rows it changed; a 422's message reaches the console at its line and position;
  cancel posts to the handle; `USE WAREHOUSE` changes what the next statement sends and not
  another connection's; a 429 is retried; the settings round-trip through `data_sources.toml`.
  **As built:** the settings are a data source's `account`, `user`, `sign_in` (`with =
  "key-pair"` and its `private_key_file`, `"programmatic-access-token"` or `"oauth"`), a
  `password_command` for an OAuth token, `warehouse`, `role`, `database`, `schema` and
  `endpoint`; the passphrase or token is the data source's password, and the engine looks for
  a passphrase only once the key file turns out to be encrypted, as for an SSH key.
  Connecting runs `SHOW DATABASES LIMIT 1`, which needs no warehouse. A `NUMBER` keeps its
  digits, a `TIMESTAMP_TZ` shows its offset as `+01:00`, and a `TIMESTAMP_LTZ` is written in UTC
  with a `Z`. A `USE` answers with one row saying what later statements use. The dialog's rows,
  Snowflake's logo (Simple Icons') and its place under **Other cloud services** came forward
  from C5g, as the compiler asked for them; the time limit, the MCP role and the kittest stay
  there. The explorer lists nothing until C5e.
- **C5e — Databases, schemas and objects in the explorer** (built): the levels above from `SHOW`,
  paged with `LIMIT … FROM`, the filter as `LIKE`; columns with their types; **Show
  definition**; **Found on the server**; **Open data**.
  **Exit:** replayed, the conformance walk visits two databases, a schema with a table, a
  transient table, a view, a materialized view and a stage; a level of schemas pages in three
  requests; every statement the explorer sends is a `SHOW`, and none names a warehouse it
  would resume; **Show definition** of a table writes its `CREATE TABLE` and of a view its
  text.
  **As built:** a schema's children are three folders, **tables**, **views** (materialized ones
  among them) and **stages**, each its own `SHOW`; a stage is a node kind of its own
  (`NodeKind::Stage`, with `FolderKind::Stages`), shown with its bucket's address or as
  internal, and has no children yet. Tables are marked transient, temporary, dynamic, Iceberg
  or external, views secure. Whether `LIMIT … FROM 'name'` starts at the name or after it isn't
  documented, so a page after another asks for one row more and drops a repeat; `SHOW STAGES`
  and `SHOW COLUMNS` take no `LIMIT` and are read whole. Names in the statements are always
  double-quoted, which Snowflake reads exactly. **Show definition** of a table writes its
  columns' types, `NOT NULL`, defaults and `CLUSTER BY` from `SHOW TABLES` and `SHOW
  COLUMNS`. **Open data** reads `SELECT * FROM DB.SCHEMA.T LIMIT 1000`, quoting only the names
  Snowflake's folding would change.
- **C5f — The time limit and the warehouse** (built): `CostGuard` gains the time budget
  (`stop_after_seconds`), sent as `timeout`; a 408 explained; Test connection's warehouse,
  size, state and own limit.
  **Exit:** replayed, a statement on a data source with a 10-minute limit is sent with
  `timeout` 600, and one without a limit with none; a 408 fails naming the limit and the
  warehouse; Test connection says *warehouse ANALYTICS_WH, X-Small, suspended*; the limit
  round-trips as `stop_after_seconds`, and a file without it reads as no limit.
  **As built:** the limit is `CostGuard::stop_after`, a `TimeLimit` of whole seconds that can't
  be zero (Snowflake reads `0` as its longest, seven days), written as `stop_after_seconds`; it
  holds nothing back, so `CostGuard::is_on` is unchanged. A data source with a warehouse
  connects and pings with `SHOW WAREHOUSES LIKE`, and reads the warehouse's own
  `STATEMENT_TIMEOUT_IN_SECONDS` with `SHOW PARAMETERS … IN WAREHOUSE` when connecting; Test
  connection says *warehouse ANALYTICS_WH (X-Small, suspended; stops statements after 1 h)*, or
  that the role sees no warehouse of that name. One without a warehouse still probes with `SHOW
  DATABASES LIMIT 1`. A statement Snowflake stops without a limit of DbRover's says it was
  Snowflake's own `STATEMENT_TIMEOUT_IN_SECONDS`. The 408's code and message are a guess in the
  exchanges, for the live check.
- **C5g — Snowflake in the data source dialog** (built): **New data source › Other cloud services ›
  Snowflake**, with **Account**, **User**, **Sign in with** (key pair, programmatic access
  token, or OAuth token from a command), **Private key file** and its passphrase,
  **Warehouse**, **Role**, **Database**, **Schema** and **Stop statements after** (10 minutes
  for a new one), each taking `${NAME}` placeholders; Snowflake's logo; the MCP server's
  read-only mode (statements classified, an **MCP role** sent in place of the data source's
  role, so Snowflake's grants are what limit an MCP client).
  **Exit:** a kittest adds a Snowflake data source from the menu and it saves as typed, with
  its 10-minute limit; a key-pair data source without a key file is refused when saving.
  **As built:** what was left after C5d: **Stop statements after**, in minutes (`0.5` is thirty
  seconds, seven days at most), 10 for a new data source; and the **MCP role**, which
  `ConnectionConfig::with_user` puts in the data source's `role`. An MCP connection signs in as
  the data source's own user with its own key or token
  (`DriverKind::mcp_login_has_password` is false for Snowflake), so no second secret is kept,
  and Snowflake's grants to the role are what limit an MCP client.
- **C5h — The handoff** (built): `execute_as_files` as `COPY INTO '<folder>' FROM (<query>)` with the
  data source's **Storage integration**, `FILE_FORMAT = (TYPE = PARQUET)` and `HEADER = TRUE`,
  into the folder the run owns (S3, Google Cloud Storage as `gcs://`, Azure as `azure://`).
  **Exit:** replayed, a report source with a handoff sends the `COPY INTO` with the
  integration and the folder, and its files are found by listing the folder; a data source
  without an integration is an error that says to set one.
  **As built:** S3 only: `HandoffSupport` names one provider an engine writes to, and S3 is
  the providers' first; Google Cloud Storage and Azure, which `COPY INTO` also writes to, wait
  for a report that needs them. The files are `data_0_0_0.snappy.parquet` and so on, which the
  run finds by listing the folder. The integration is the data source's **Storage
  integration** (`storage_integration`), always double-quoted. The planning check (a handoff to
  a bucket on S3, with a prefix) is RS7's, unchanged.
- **C5i — Manual, demo note and the exit** (built): a page in the manual's Data sources part,
  **Snowflake**, the C5 demo note in the roadmap with the live checks, and the exit test.

**Exit:** Snowflake tested with exchanges replayed in CI, in one test that goes through the
whole of C5 (`c5_exit_a_key_pair_data_source_through_the_whole_of_c5`, in
`crates/dbrover-driver-snowflake/src/tests/exit.rs`, beside the replay server it needs): a key-pair data source connects
and names its warehouse; the explorer reaches a column with nothing but `SHOW`; a query is paged
over gzipped partitions with its values as Snowflake shows them; `USE WAREHOUSE` moves one
console; a statement past the time limit is stopped and says so; cancel stops one by its handle.
Tried live by the user: the demo note's list, and the ignored live test.

**Met** in CI, against `exchanges/exit.json`: Test connection says *warehouse ANALYTICS_WH
(X-Small, suspended)*; the explorer reaches `SHOP › PUBLIC › tables › ORDERS › PLACED`
(`TIMESTAMP_NTZ(3)`) with four `SHOW`s; a query is read over three partitions, two gzipped,
its timestamps as Snowflake writes them, `NULL` among them; after `USE WAREHOUSE big_wh` the
next statement goes to `BIG_WH` and is stopped at the 10-minute limit, saying so; cancel stops
another by its handle; and a second console starts on `ANALYTICS_WH`. Not yet tried against
Snowflake itself.

#### C5's open questions

Settled above where the documentation was enough; these are the user's to decide, or need an
account to see:

1. **Checking and estimating with `EXPLAIN`.** It needs no warehouse and would underline errors
   as they are typed and say how many bytes a statement may read, but each is a compile billed
   as cloud services past 10 % of the day's warehouse credits, and bytes aren't what Snowflake
   bills. C5 leaves it out; it is a small layer if the user wants it, on every pause in typing
   or only before running.
2. **The default limit,** 10 minutes for a new data source. Shorter guards more; longer suits
   reports on large warehouses, which can raise their own.
3. **A browser sign-in.** C5 takes OAuth tokens from a command; Snowflake OAuth in the browser
   (a security integration the administrator creates, then an authorization code with PKCE on
   a loopback address) is a layer of its own, as Entra ID's browser sign-in is, if users need
   it more than a key pair or a programmatic access token.
4. **Arrow through the private protocol.** Settled as no for C5 (above); recorded so a user
   with large results and no bucket can reopen it.
5. **Seen only live:** a timeout's code and message, the text of `VARIANT`, `GEOGRAPHY` and
   `VECTOR`, whether a request's `timeout` can exceed a warehouse's limit, whether a
   `NUMBER` with a scale keeps its trailing zeros, and how names in the request's context
   fold (the reference calls them case-sensitive).

### C6 — Databricks SQL

Started on 2026-11-24, after C5. Databricks's SQL warehouses, on all three clouds: a driver over
the Statement Execution API, Unity Catalog's catalogs, schemas and tables browsed through Unity
Catalog's own REST API, signed in with a personal access token, OAuth, or Entra ID on Azure,
speaking Databricks SQL. Databricks bills the time a warehouse runs, as Snowflake does, so C6
reuses the time budget C5 gave C0's cost guard; unlike Snowflake's, its API answers in Arrow,
so C6 is where RS6's columnar path meets a warehouse.

#### What Databricks does, from its documentation

Read from Databricks's REST reference (`docs.databricks.com/api`: the Statement Execution API,
Unity Catalog's catalogs, schemas, tables, table summaries and volumes, SQL warehouses, query
history), its pages on authentication (personal access tokens, OAuth for service principals and
for users, the Databricks CLI's `auth token`), Azure Databricks's page on Entra ID tokens, the
SQL reference's `EXPLAIN`, `STATEMENT_TIMEOUT` and identifiers pages, the warehouse types and
pricing pages, and the official SDKs' sources (`databricks-sdk-py`'s `sql.py` and `catalog.py`,
whose docstrings are the reference's), on 2026-11-24. Nothing below has been tried against a
workspace; there is no official emulator to try it against (see
[Testing C6 without an account](#testing-c6-without-an-account)). What only Databricks's own
Python connector shows, and the public reference doesn't, is marked *undocumented*: C6 doesn't
use it.

| Question | Databricks's Statement Execution API and Unity Catalog |
| --- | --- |
| Where it answers | The workspace's own host: `<name>.cloud.databricks.com` on AWS, `adb-<workspace id>.<n>.azuredatabricks.net` on Azure, `<workspace id>.<n>.gcp.databricks.com` on Google Cloud. Every API below is under it. |
| Running a statement | `POST /api/2.0/sql/statements` with `statement` (16 MiB at most), `warehouse_id` (required), `catalog` and `schema` (the defaults its names start from), `parameters` (named `:markers` only, each `{name, value, type}`, `value` a string; "positional parameters denoted by a `?` marker are not supported"), `row_limit`, `byte_limit`, `disposition` (`INLINE`, the default, or `EXTERNAL_LINKS`), `format` (`JSON_ARRAY`, the default, `ARROW_STREAM` or `CSV`; "`ARROW_STREAM` and `CSV` are supported only with `EXTERNAL_LINKS`"), `wait_timeout` (`0s`, or 5 to 50 seconds; 10 by default: how long the request waits for the statement) with `on_wait_timeout` (`CONTINUE` or `CANCEL` past it), and `query_tags` (`{key, value}`, 20 kept). `0s` answers at once with the statement's id. There is no request id of the client's: a submission whose answer was lost may have run, and Databricks's SDKs don't send a `POST` again after a read timed out. |
| Where a statement is | `GET /api/2.0/sql/statements/{statement_id}`: `status.state` is `PENDING`, `RUNNING`, `SUCCEEDED`, `FAILED`, `CANCELED` or `CLOSED`; a failed statement is HTTP 200 with `status.error` (`error_code`, `message`) and `status.sql_state`; only a request Databricks refused (a bad field, a warehouse it can't find, a token it won't take, throttling) has another status. The state may lag by "up to 5 seconds". A statement not polled for 15 minutes is abandoned, a result can be read for an hour after it succeeds, and a statement is gone (404) 12 hours after it ends. Only the user who ran a statement can read it. |
| Cancelling | `POST …/{statement_id}/cancel` answers `{}` on receipt; "cancelation might silently fail", and the next poll says whether it did. No close or delete is documented (the connector's `DELETE` is *undocumented*); a statement closes once its last chunk is fetched. |
| Results | `manifest`: `format`, `schema.columns` (each `name`, `position`, `type_name`, `type_text` such as `DECIMAL(10,2)` or `TIMESTAMP_NTZ`, `type_precision`, `type_scale`), `total_chunk_count`, `chunks` (`chunk_index`, `row_offset`, `row_count`, `byte_count`), `total_row_count`, `truncated`. `result`: chunk 0, as `data_array` for `INLINE` or `external_links` for `EXTERNAL_LINKS`, with `next_chunk_index` and `next_chunk_internal_link`. Chunk *n* is `GET …/{statement_id}/result/chunks/{n}`, in any order, several at once. `INLINE` fails a result past 25 MiB; `EXTERNAL_LINKS` stops at 100 GiB. |
| Values in `JSON_ARRAY` | Each a JSON string, or `null` for `NULL`. How each type is written (dates, timestamps, decimals, binary, `ARRAY`, `MAP`, `STRUCT`, `VARIANT`, intervals) isn't documented. |
| External links | A presigned (AWS), SAS (Azure) or signed (Google Cloud) URL per chunk, valid 15 minutes at most (`expiration`); a chunk asked for again gives a fresh one. The download must carry no `Authorization` header, and must carry the link's `http_headers`, which may hold a decryption key. An `ARROW_STREAM` chunk is one Arrow IPC stream. No compression is documented (the connector's `LZ4_FRAME` is *undocumented*). An administrator can have external links turned off. |
| Arrow | **Yes, through external links:** `ARROW_STREAM` with `EXTERNAL_LINKS`. `INLINE` answers only `JSON_ARRAY` (Arrow inline is a preview of a second API version, for real-time warehouses only). |
| Sessions | **None documented:** the API has no session or setting field, so each statement carries its own `catalog` and `schema`. The connector opens sessions with `POST /api/2.0/sql/sessions` and sends their settings (`STATEMENT_TIMEOUT`, `TIMEZONE`, `QUERY_TAGS`), *undocumented*. |
| Errors | A statement's: `[ERROR_CLASS] message … SQLSTATE: 42703; line 1 pos 7`, the class and SQLSTATE stable, the words not. A request's: HTTP 400, 401, 403, 404, 409, 429, 500, 503 or 504 with `{"error_code", "message"}`. The SDKs send a request again on 429 and 503, after `Retry-After` (1 s without it), then a pause growing to 10 s, for 300 s at most. |
| Sign-in | A bearer token in `Authorization`: a personal access token (a user's or a service principal's; up to the workspace's maximum, typically two years, revoked after 90 days unused); an OAuth access token for a service principal, from `POST /oidc/v1/token` with `grant_type=client_credentials`, `scope=all-apis` and the client's id and secret, for an hour; an OAuth access token for a user, from `/oidc/v1/authorize` with PKCE and a loopback redirect, which `databricks auth login` does and `databricks auth token <host>` then prints (`{access_token, token_type, expiry}`, refreshed by the CLI); on Azure, an Entra ID token for the resource `2ff814a6-3304-4ab8-85cb-cd0e6f879c1d` (`az account get-access-token --resource …`). |
| What a statement costs | The warehouse's time while it runs, in DBUs an hour by its size (serverless: 2X-Small 4, X-Small 6, Small 12, Medium 24, doubling to 4X-Large's 528), times a price per DBU by cloud, region and plan. A warehouse stops after `auto_stop_mins` idle (10 for a new serverless one, 1 at least; 10 at least for pro and classic) and "running a query against a stopped warehouse starts it automatically": in 2 to 6 seconds serverless, about 4 minutes pro or classic. |
| Time limits | `STATEMENT_TIMEOUT`, two days by default and at most, set by `SET` in a session, on a warehouse (`statement_timeout`, which restarts it), or by an administrator for every warehouse; the API has no field for it, and its sessions are *undocumented*. `wait_timeout` with `on_wait_timeout=CANCEL` stops a statement after 50 seconds at most. |
| The warehouse | `GET /api/2.0/sql/warehouses/{id}`: `name`, `state` (`STARTING`, `RUNNING`, `STOPPING`, `STOPPED`, `DELETING`, `DELETED`), `cluster_size` (`2X-Small` to `5X-Large`), `enable_serverless_compute`, `warehouse_type` (`PRO`, `CLASSIC`), `auto_stop_mins`, `num_clusters`, `statement_timeout`, `health`. A read of the warehouse isn't among what starts it. |
| Catalog | Unity Catalog's REST API, `/api/2.1/unity-catalog/`: `catalogs`, `schemas?catalog_name=`, `tables?catalog_name=&schema_name=` (`omit_columns`, `omit_properties`), `tables/{full_name}` (its `columns`, each with `type_text`, `nullable`, `comment`, `partition_index`; `table_type` `MANAGED`, `EXTERNAL`, `VIEW`, `MATERIALIZED_VIEW`, `STREAMING_TABLE`, `FOREIGN`, `METRIC_VIEW` and clones; `data_source_format`; `view_definition`), `table-summaries` (`catalog_name`, with `schema_name_pattern` and `table_name_pattern` as `LIKE` patterns), `volumes`. Paged with `max_results` and `page_token` until no `next_page_token` comes (a page may be empty): a thousand catalogs, schemas or functions a page at most, ten thousand table summaries or volumes, but **50 tables**. None of it is a statement, so none of it needs a warehouse. `hive_metastore`, a workspace's legacy catalog, "appears as a top-level catalog"; whether these APIs list its tables isn't documented. |
| Names | Backticks, a backtick doubled inside; names are case-insensitive and Unity Catalog stores them in lower case; Databricks "does not enforce ANSI reserved words", though join keywords as aliases need backticks. `sqlparser` 0.63 has a `DatabricksDialect`. |
| `EXPLAIN` | Plain, `EXTENDED`, `CODEGEN`, `COST` and `FORMATTED`. `EXPLAIN COST` gives the optimized logical plan with each node's `Statistics(sizeInBytes=…, rowCount=…)` where statistics exist. It is a statement: it needs a warehouse and starts a stopped one. |
| Query history | `query_tags` show in `system.query.history`, the Query History page and `GET /api/2.0/sql/history/queries`, whose `query_id` is the statement's id. |
| A local server | None of Databricks's. MiniLake (MIT, not Databricks's) serves the Statement Execution API and Unity Catalog, but runs DuckDB's SQL behind them. |

#### How the pieces fit

- **Databricks runs on C0's jobs.** `POST …/statements` with `wait_timeout` `0s`, `GET …/{id}`,
  a chunk's `GET` and `…/cancel` are `JobService`'s submit, poll, page and cancel, so `Jobs`
  polls with C0f's growing pause and gives the cursor, cancel and progress handles. Waiting up
  to 50 seconds in the request would save a poll on a short statement, but leave nothing to
  cancel meanwhile, as for BigQuery and Snowflake; `0s` it is. A submission that Databricks
  answers with 429 or 503 is sent again after its `Retry-After`, since it wasn't accepted; one
  whose answer was lost isn't, since it may have run, and its error says so.
- **Its own HTTP client,** `dbrover-cloud`'s, as BigQuery's and Snowflake's: no Databricks SDK
  (there is none in Rust), no ODBC or JDBC, no Thrift. Every request carries `User-Agent`
  `DbRover/<version>` and every statement the query tag `dbrover`, so an administrator finds
  DbRover's in the query history. A token goes only over HTTPS or to this machine; an external
  link's download never carries it.
- **Sign-in in `dbrover-cloud`,** a `databricks` module beside `snowflake`, four ways:
  - *Personal access token:* a secret in the keychain, or W9's password command, sent as it is.
  - *OAuth for a service principal:* the data source names the client id and keeps the client
    secret as its password; DbRover asks the workspace's `/oidc/v1/token` for an hour's token
    and keeps it in C0b's `TokenCache`.
  - *Databricks CLI:* `databricks auth token <host>`, run without a shell as C0c runs `az`,
    after the user's own `databricks auth login`. This is OAuth for a user: the CLI did the
    browser's part and refreshes the token, so DbRover holds no refresh token.
  - *Azure CLI:* C0c's Entra ID sign-in, with Azure Databricks as a new resource.
- **One dialect.** `Dialect::Databricks` in `dbrover-sql`: backticks, names left bare when they
  are lower case and plain (Databricks reads them case-insensitively, and Unity Catalog stores
  them so), strings in either quote with backslash escapes, `--` and `/* */` comments, `sqlparser`'s
  `DatabricksDialect` for the syntax check, Databricks SQL's functions for completion, `EXPLAIN`
  for ⌥⌘E, `information_schema` hidden unless **System** is ticked, and the verbs that write
  (DML, DDL, Delta's `MERGE`, `COPY INTO`, `OPTIMIZE`, `VACUUM`, `RESTORE`, `REFRESH`, grants)
  and administration (`USE`, `SET`).
- **A console's context is DbRover's to keep,** as on Snowflake. A connection holds the catalog
  and schema it sends with every statement, starting from the data source's; a console's `USE
  CATALOG`, `SET CATALOG`, `USE SCHEMA`, `USE DATABASE` and `USE <schema>` change them without a
  request. The warehouse is the data source's: Databricks has no `USE WAREHOUSE`. What would
  need a session (`SET` of a setting or a variable, `RESET`, `DECLARE`, temporary views and
  functions, `BEGIN`, `COMMIT` and `ROLLBACK`) is refused before it is sent, saying that
  Databricks's API keeps nothing from one statement to the next: sent, a `SET` would answer as if
  it had worked and be lost.
- **Unity Catalog on top, without a warehouse.** The explorer starts with the catalogs Unity
  Catalog lists (shared, foreign and system ones marked), then schemas, then each schema's
  tables (managed, external, foreign and clones, marked by format: Delta, Iceberg, Parquet…),
  views (metric views among them), materialized views and streaming tables, and volumes, then
  columns with their types, every level from Unity Catalog's REST API a page at a time. A filter
  on a schema's tables goes to `table-summaries` as a `LIKE` pattern; on catalogs and schemas it
  is applied to what is listed. **Found on the server** is `table-summaries` with the pattern,
  catalog by catalog, a hundred matches at most. None of it is a statement, so browsing never
  starts a stopped warehouse.
- **Rows as text in the console, through external links.** The console asks for `JSON_ARRAY`
  with `EXTERNAL_LINKS`, not `INLINE`: `INLINE` fails a result past 25 MiB, which a console's
  `SELECT *` reaches easily, and a statement can't be run again to fetch it another way, since
  it may have written. Each chunk is fetched from its link when the console pages to it, and its
  values are Databricks's own text, shown as they come (ADR 0004). This costs one download more
  than `INLINE` per chunk, chunk 0 included.

#### Rows and columnar batches in C6

ADR 0007 and RS6 named Databricks's `ARROW_STREAM` as a columnar answer, and
[Reports at scale](reports-at-scale.md) left Databricks's external links to C6 as its own
handoff. Both hold, as one path:

- **A report's source reads Arrow.** `Connection::execute_for_batches` submits the statement
  with `ARROW_STREAM` and `EXTERNAL_LINKS`; the cursor's `batches` fetches each chunk's Arrow IPC
  stream from its link (a few chunks ahead, since chunks may be read in any order), reads it with
  `arrow-ipc` (already built for ClickHouse, RS6e), and hands its batches to the workspace's
  appender. Bulk columns pass as they are; any other (`ARRAY`, `MAP`, `STRUCT`, `VARIANT`,
  `BINARY`, intervals) is turned into text, as ADR 0007 asks. A link past its `expiration` is renewed by asking for its chunk again.
- **This is C6's handoff.** The files are Databricks's, in its own storage, at addresses it signs
  for the run, and gone with the statement: no bucket for the report to name, no storage
  credential for an administrator to create, nothing for the run to delete. RS7's `handoff =`
  setting is refused on a Databricks source when the report is planned, saying that its results
  already reach DuckDB as Arrow files; `HandoffSupport` stays `None` for it.
- **What the documented API doesn't give:** compressed chunks (the connector's `LZ4_FRAME` is
  *undocumented*), so a chunk is downloaded whole; and Arrow inline, so even a small report
  source takes a download per chunk.

#### Warehouse time and the time limit

C5 gave C0's cost guard a time budget, **Stop statements after** (`stop_after_seconds`).
Databricks bills a warehouse's time as Snowflake does, so a Databricks data source has the
same limit; what differs is who keeps it:

- **DbRover keeps the limit.** The Statement Execution API has no timeout field, and the
  sessions that would carry `STATEMENT_TIMEOUT` aren't documented. So the poll that finds a
  statement still running past the limit cancels it and fails it, saying which limit stopped it,
  that the warehouse was billed until then, and where to raise it, as Athena's byte limit stops a
  query at a poll (C3). The poll's pause is two seconds at most, so a statement stops within
  about two seconds of its limit, and the next poll confirms the cancel. A warehouse's or the
  workspace's own `STATEMENT_TIMEOUT` still applies, and Test connection names the warehouse's. A
  new Databricks data source starts at 10 minutes, as a new Snowflake one does; cleared, only
  Databricks's own limit applies (two days unless an administrator set less).
- **Nothing asks before a statement runs, and nothing checks one as it is typed.** Databricks
  can't say how long a statement will run, and an `EXPLAIN` is a statement that starts a stopped
  warehouse: `estimate_cost` and `validate` answer `None`, as on Snowflake, and the syntax check
  alone runs as the user types.
- **`EXPLAIN COST` in Explain report.** Explaining a report is something the user asks for, so
  there a Databricks source's statement is explained with `EXPLAIN COST`, its plan shown as
  Databricks's text, and the estimate beside it is the bytes of the plan's relations, *at most*
  what the statement reads (Delta's file skipping reads less). It starts a stopped warehouse, and
  the explain says so beforehand. This is the `EXPLAIN COST`
  [Reports at scale](reports-at-scale.md#each-sources-plan-and-estimated-cost) planned.
- **What DbRover runs by itself needs no warehouse.** The explorer, **Show definition**,
  **Found on the server** and Test connection read Unity Catalog's and the warehouses' REST APIs.
  **Show definition** of a view, materialized view or streaming table is its `view_definition`;
  of a table, a `CREATE TABLE` DbRover writes from its columns (types, `NOT NULL`, comments,
  `USING` its format, `PARTITIONED BY` its partition columns). **Open data** runs ``SELECT * FROM
  `catalog`.`schema`.`t` LIMIT 1000``, which starts the warehouse, as Databricks's own sample
  data does; the manual says so.
- **The warehouse in sight.** Connecting and Test connection read the warehouse, which doesn't
  start it, and name it, its size, whether it is serverless, its state and its own limit:
  *warehouse Shared (Small, serverless, stopped; stops statements after 1 h)*. The data source
  names the warehouse by its id, or by the HTTP path Databricks's connection details show
  (`/sql/1.0/warehouses/<id>`), which DbRover reads the id from.
- **After it runs, what it took.** The result line shows the elapsed time as for every engine;
  the API reports no bytes or DBUs for a statement.

#### Testing C6 without an account

- **Exchanges written from the reference, replayed on `127.0.0.1`.** As for Snowflake: a test
  server answers the driver's requests from files of exchanges, in order, over every API C6 uses
  (statements, chunks, cancel, Unity Catalog, warehouses, `/oidc/v1/token`), checks the headers
  that matter (the bearer token, the `User-Agent`, and that no download from a link carries the
  token), and serves the external links themselves at addresses on the same server, a link's
  body either JSON written in the file or an Arrow IPC stream the test builds from arrays. The
  data source points at the server as its host. What the reference doesn't show (how each type
  is written in `JSON_ARRAY`, a refused token's and an unknown warehouse's status and words, the
  text of a cancelled statement's error) is listed in the README beside the files for the live
  check. These run on every pull request.
- **No emulator, nightly or otherwise.** None is Databricks's, and MiniLake answers the API with
  DuckDB's SQL, so it would show DbRover's requests are well formed, which the replay already
  does, and nothing of Databricks's SQL or values. Nothing joins `docker-compose.yml` or the
  nightly job.
- **A live test the user runs.** An `#[ignore]`d test runs the replayed scenarios' checks
  against a workspace when `DBROVER_TEST_DATABRICKS_LIVE` names a host and a warehouse id and
  `DBROVER_TEST_DATABRICKS_TOKEN` a token, over the `samples` catalog every workspace has. Free
  Edition's serverless warehouse is enough; CI never sets it.
- **Sign-in:** tokens and secrets the tests make; never `~/.databrickscfg`, the Databricks CLI's
  token cache, or the Azure CLI's.

#### Layers

Each layer is one pull request in a stack, useful and tested on its own, with no Databricks
workspace.

- **C6a — Plan:** this section, C6's rows in [Decisions](#decisions) and [Risks](#risks), and
  the roadmap's entry in layers.
- **C6b — The Databricks dialect** (built): `Dialect::Databricks` in `dbrover-sql`: backticks and
  lower-case bare names, strings in either quote with backslash escapes, `sqlparser`'s
  `DatabricksDialect` for the syntax check, Databricks SQL's functions for completion, `EXPLAIN`,
  `information_schema` hidden, the verbs that write (Delta's among them) and administration's,
  with a corpus of Databricks's statements and the gaps `sqlparser` rejects wrongly, and a
  classify corpus for read-only mode.
  **Exit:** the corpus passes or names its gaps; a script with backticked names, `"…"` strings,
  backslash escapes and comments splits and formats as Databricks reads it; read-only mode
  classifies the classify corpus (`OPTIMIZE`, `VACUUM`, `RESTORE`, `MERGE` and `COPY INTO` as
  writes, `DESCRIBE HISTORY` and `SHOW` as reads).
  **As built:** 397 functions for completion. `sqlparser` 0.63's `DatabricksDialect` reads every
  query and change in the corpus but three, which are its gaps: a table's version after an `@`
  (`orders@v3`), `INSERT INTO t BY NAME`, and `INSERT INTO t REPLACE WHERE …`. In the classify
  corpus it reads neither those two inserts nor Delta's `COPY INTO`, `VACUUM`, `RESTORE`, nor a
  `CREATE TABLE … USING delta`: read-only mode refuses each as a statement it can't classify,
  which is what it does to a write, and the corpus names them. `OPTIMIZE`, which `sqlparser`
  reads, is administration, as ClickHouse's is. `DESCRIBE TABLE`, `HISTORY`, `DETAIL`,
  `EXTENDED` and the other one-word kinds, and `EXPLAIN COST`, `EXTENDED`, `FORMATTED` and
  `CODEGEN`, are read without that word to be classified. Differences from the plan: `Quoting`
  (in `dbrover-core`) gains `quote_escape`, since Spark reads `'it''s'` as two strings side by
  side and joins them into `its`, so DbRover writes a quote in a Databricks string as `\'`; and
  the object helpers write no Databricks DDL in C6, as for Snowflake.
- **C6c — Databricks's sign-in** (built): the `databricks` module in `dbrover-cloud`: a personal access
  token; a service principal's token from `/oidc/v1/token`, kept in a `TokenCache`; the
  Databricks CLI's `auth token`; and Entra ID's Azure Databricks resource.
  **Exit:** against a token endpoint on `127.0.0.1`, a client id and secret get a token sent as
  the form and basic sign-in the reference shows, reused until five minutes before it expires;
  a refused secret's message reaches the error; the CLI's JSON (`access_token`, `expiry`) is read
  from a stand-in program, and a CLI that isn't installed or isn't signed in says which command
  to run; the Azure resource asks `az` for `2ff814a6-…`; no type that holds a secret prints it.
  **As built:** `DatabricksSignIn` hands out the bearer token for each of the four ways:
  `Token` sends a personal access token as it is; `ServicePrincipalSignIn` posts
  `grant_type=client_credentials` and `scope=all-apis` with the client's id and secret as HTTP's
  basic scheme, and keeps the token in a `TokenCache` (an hour when the answer doesn't say);
  `CliSignIn` runs `databricks auth token <workspace>` and reads its `access_token` and `expiry`;
  `EntraDatabricksSignIn` asks C0c's Entra sign-in for the new `EntraResource::AzureDatabricks`,
  `2ff814a6-3304-4ab8-85cb-cd0e6f879c1d/.default`, and caches it. Running a CLI (no shell, a
  30-second limit, no console window on Windows, Homebrew's folders on a Mac) moved out of the
  `entra` module into one both share, `program`. The stand-in token endpoint now hands back the
  headers it was sent, so the test sees the basic sign-in.
- **C6d — Databricks: settings and statements as jobs** (built): `ConnectionConfig::Databricks` and
  `DriverKind::Databricks` with the host, sign-in, warehouse, catalog, schema and C0's cost
  guard; a `dbrover-driver-databricks` crate implementing `JobService` over `dbrover-cloud`'s
  client: `wait_timeout=0s`, the poll's states, chunks through their external links, cancel,
  retries on 429 and 503, values as text, the connection's context and `USE`, the refusals of
  what needs a session; the engine's connect arm and the app's arms the compiler asks for; the
  replay server.
  **Exit:** replayed, a statement is submitted with its catalog, schema, query tag and
  `wait_timeout` `0s`, polled through `PENDING` and `RUNNING` to `SUCCEEDED`, and read over three
  chunks, each downloaded from its link without the token; `NULL` and empty text stay apart; a
  failure's message reaches the console at its line and position; cancel posts to the statement;
  a 429 is sent again after its `Retry-After`; `USE CATALOG` changes what the next statement
  sends and not another connection's; `SET` is refused saying why; the settings round-trip
  through `data_sources.toml`.
  **As built:** the settings are a data source's `host` (a host, or a whole address for a
  private link or a test server), `sign_in` (`with = "personal-access-token"`,
  `"service-principal"` and its `client_id`, `"databricks-cli"`, or `"azure-cli"` and an
  optional `tenant`), `warehouse` (its id), `catalog` and `schema`; the token or client secret
  is the data source's password, and the CLIs' sign-ins ask the keychain for nothing.
  Connecting reads the warehouse (`GET /api/2.0/sql/warehouses/{id}`), which starts nothing, and
  so does each ping; Test connection names it (C6f adds its size and state). Every statement
  carries the query tag `dbrover`. A chunk's link the storage refuses (400, 403, 404 or 410) is
  renewed once by asking for its chunk again, which every reader of links needs, not only
  C6h's. The replay server serves the links itself, at `{endpoint}/links/…`. The dialog's rows,
  a logo and Databricks's place under **Other cloud services** came forward from C6g, as the
  compiler asked for them, as Snowflake's did; the time limit, the MCP token and the kittest
  stay there. The logo is a glyph of stacked layers drawn for DbRover in Databricks's red,
  rather than Databricks's own mark. The explorer lists nothing until C6e.
- **C6e — Unity Catalog in the explorer** (built): catalogs, schemas, tables, views, materialized views,
  streaming tables and volumes, columns with their types, a page at a time from Unity Catalog's
  REST API; **Show definition**; **Found on the server**; **Open data**.
  **Exit:** replayed, the conformance walk visits two catalogs, a schema with a Delta table, an
  Iceberg table, a view, a materialized view and a volume; a schema of 120 tables pages in three
  requests of 50; a filter goes to `table-summaries`; no request the explorer sends is a
  statement; **Show definition** of a table writes its `CREATE TABLE` and of a view its text.
  **As built:** a schema's children are three folders, **tables** (managed, external, foreign,
  streaming tables and clones), **views** (metric and materialized views among them) and
  **volumes**, a node kind of its own (`NodeKind::Volume`, with `FolderKind::Volumes`), shown
  as managed or with its bucket's address, with no children yet. Unity Catalog lists a schema's
  tables and views together, so each folder lists them and keeps its own; a table is marked by
  its format (Delta, Iceberg, Parquet) and its type (external, foreign, streaming, shallow
  clone), a catalog as shared, foreign or system, and the `system` catalog and
  `information_schema` are hidden unless **System** is ticked. A filtered folder asks
  `table-summaries`, which says a table's type but not its format, so a filtered table's
  detail names less. **Found on the server** skips the system catalog. **Show definition** of
  a metric view writes its YAML in `WITH METRICS LANGUAGE YAML AS $$…$$`, and of a table adds
  `LOCATION` for an external one and its `COMMENT`. **Open data** reads ``SELECT * FROM
  main.`Sales EU`.orders LIMIT 1000``, backquoting only the names that need it.
  `hive_metastore` is marked *legacy Hive metastore*; where Unity Catalog's API refuses to list
  what it holds, it shows empty rather than failing each time it is opened, as the open
  question's default settled, while any other catalog's refusal is still an error.
- **C6f — The time limit and the warehouse** (built): the time budget kept by cancelling at the poll
  past it, the warehouse's name, size, state and own limit in Test connection, and the
  warehouse's HTTP path read as its id.
  **Exit:** replayed, a statement on a data source with a 2-second limit is cancelled at the
  first poll past it and fails naming the limit and the warehouse; one without a limit runs
  on; Test connection says *warehouse Shared (Small, serverless, stopped)*; connecting reads the
  warehouse and sends no statement; `/sql/1.0/warehouses/abc123` saves as `abc123`.
  **As built:** the poll that finds a statement `PENDING` or `RUNNING` past
  **Stop statements after** posts its cancel, and so does every poll after it until Databricks
  says it ended, since its cancel "might silently fail"; a statement that ends cancelled, failed
  or closed after that fails saying *DbRover stopped the statement after 10 min, this data
  source's limit, and warehouse abc123 was billed until then*, and one that succeeded in between
  keeps its result. Test connection reads the warehouse's `cluster_size`,
  `enable_serverless_compute` or `warehouse_type`, `state` and its own `statement_timeout`, as
  *warehouse Shared (Small, serverless, stopped; stops statements after 1 h)*. Both the driver
  and the dialog read an HTTP path as the id, so a data source file holding the path still
  connects. `CostGuard::stop_after` is unchanged: the same `stop_after_seconds`, kept by the
  driver here rather than the engine.
- **C6g — Databricks in the data source dialog** (built): **New data source › Other cloud services ›
  Databricks**, with **Host**, **Sign in with** (personal access token, OAuth for a service
  principal with its **Client ID**, Databricks CLI, Azure CLI), the token or secret, **SQL
  warehouse**, **Catalog**, **Schema** and **Stop statements after** (10 minutes for a new
  one), each taking `${NAME}` placeholders; Databricks's logo; the MCP server's read-only
  mode, with an **MCP token** (a service principal's, granted only what reading needs) in place
  of the data source's own.
  **Exit:** a kittest adds a Databricks data source from the menu and it saves as typed, with its
  10-minute limit; one without a host or a warehouse is refused when saving, as is a service
  principal without its client id.
  **As built:** what was left after C6d: **Stop statements after**, in minutes, 10 for a new
  data source and two days at most (Databricks's own longest `STATEMENT_TIMEOUT`, past which a
  limit of DbRover's would never be reached); the minutes' reading moved out of Snowflake's form
  into one both share. The MCP login is a service principal, **MCP client ID** and **MCP client
  secret**, rather than a token: `ConnectionConfig::with_user` signs it in with OAuth for
  machines in place of the data source's own sign-in, and the read-only level's advice names
  the grants it needs. The kittest also saves a warehouse's HTTP path as its id.
- **C6h — Reports: Arrow through external links, and `EXPLAIN COST`** (built): `execute_for_batches`
  with `ARROW_STREAM`, chunks fetched ahead from their links and read with `arrow-ipc`, columns
  outside the bulk types sent as text, expired links renewed; `handoff =` refused on a
  Databricks source at planning; Explain report's `EXPLAIN COST` and its estimate.
  **Exit:** replayed, a report source reads three Arrow chunks into DuckDB with a `DECIMAL(38,2)`,
  a `DATE`, a `TIMESTAMP` and a `BIGINT` kept as their types and an `ARRAY` as text; a link
  answered 403 as expired is renewed and read; a source with `handoff` is refused before the run
  says why; Explain report shows `EXPLAIN COST`'s plan and an *at most* estimate from its
  relations.
  **As built:** the batches' schema comes from the manifest's types, so it is known before the
  first chunk and for a result with none: `BOOLEAN`, the integers, `FLOAT`, `DOUBLE`, `DATE`,
  `TIMESTAMP` (in UTC), `TIMESTAMP_NTZ` and a `DECIMAL` of up to 38 digits keep their types,
  and every other column is text, Arrow's formatting of it (`[new, vip]` for an array), which
  can differ from the console's `JSON_ARRAY` text, as ADR 0007 allows. Each chunk's Arrow is
  cast to that schema, which also renames a zone (`Etc/UTC` to `UTC`). Three chunks are fetched
  at once, by their index from the manifest's `total_chunk_count`, each link's stream read whole
  (the documented API sends none compressed); reading links, renewing a refused one included,
  is shared with the console's JSON (`DatabricksJobs::chunk_bytes`). `Jobs` in `dbrover-core`
  gains `wait_for`, which waits for a job a driver submitted itself, as the running job the
  cancel and progress handles act on. Explain report's estimate adds up the `sizeInBytes` of
  the optimized plan's `Relation` lines (Spark's binary units), *at most*, beside the data
  source's limit, when the engine's own estimate (`estimate_cost`, `None` on Databricks) has
  none; the console and runs never ask for it. The replay server answers by path, in any order,
  what a test gives it, for the chunks fetched in parallel.
- **C6i — Manual, demo note and the exit** (built): a page in the manual's Data sources part,
  **Databricks**, the C6 demo note in the roadmap with the live checks, and the exit test.

**Exit:** Databricks tested with exchanges replayed in CI, in one test that goes through the
whole of C6: a data source connects with a service principal's token and names its warehouse,
stopped; the explorer reaches a column with nothing but Unity Catalog's API; a query is read over
chunks from their links with its values as Databricks writes them; `USE CATALOG` moves one
console; a statement past the time limit is cancelled and says so; a report source reads Arrow
chunks into DuckDB. Tried live by the user: the demo note's list, and the ignored live test.

**Met** in CI, against `exchanges/exit.json`, in
`c6_exit_a_service_principals_data_source_through_the_whole_of_c6`
(`crates/dbrover-driver-databricks/src/tests/exit.rs`): a service principal signs in with the
workspace's token endpoint, and Test connection says *warehouse Shared (Small, serverless,
stopped)*; the explorer reaches `main › sales › tables › orders › placed` (`TIMESTAMP`) with
four Unity Catalog requests and no statement; a query is read over two chunks from their links,
`NULL` among its values; after `USE CATALOG dev` the next statement goes to `dev` while a
second console still starts in `main`; a statement past a 1-second limit is cancelled and says
so; and a report's source reads an Arrow chunk with its `DECIMAL(18,2)` kept. The source's
batches reach DuckDB through RS6's loader, which this test doesn't run. Not yet tried against
Databricks itself.

#### C6's open questions

Settled above where the documentation was enough; these are the user's to decide, or need a
workspace to see:

1. **Who keeps the time limit.** C6 cancels a statement at the poll that finds it past
   **Stop statements after**, up to about two seconds late. The alternative is Databricks
   keeping it, through `SET STATEMENT_TIMEOUT` in a session of the API's *undocumented* sessions
   endpoint, which the official connector uses but the reference doesn't list. C6 keeps to the
   documented API; is the poll good enough, or is the undocumented endpoint worth its risk? And
   is 10 minutes the right default, as on Snowflake?
2. **Statements that need a session.** C6 refuses `SET` of a setting or variable, `RESET`,
   `DECLARE`, temporary views and functions, and transactions, since each would answer as if it
   worked and be lost. Should they go to Databricks as they are instead, with a warning?
3. **A browser sign-in of DbRover's own.** C6 signs a user in through the Databricks CLI
   (`databricks auth login`, then `auth token`), as C0 signs in to Azure through `az`. DbRover
   could do OAuth's authorization code with PKCE itself, on a loopback address, so that no CLI
   is needed; it would then hold a refresh token, in the keychain. A layer of its own if users
   need it.
4. **`hive_metastore`.** Whether Unity Catalog's API lists a workspace's legacy Hive metastore
   tables isn't documented. If it doesn't, C6 shows the catalog empty with a note; listing it with
   `SHOW SCHEMAS` and `SHOW TABLES` works, but those are statements that start the warehouse.
   Worth it for workspaces not yet on Unity Catalog?
5. **Explain report starts the warehouse.** `EXPLAIN COST` needs a running warehouse, so
   explaining a report with a Databricks source starts a stopped one, billed its minutes until it
   stops again. Is that acceptable for an action the user asks for, or should Databricks's
   sources be left unexplained, as Snowflake's are? Checking statements as they are typed, or
   estimating before a console's run, would do the same on every pause or run, and C6 leaves both
   out.
6. **The console through external links.** Every console result is fetched from external links,
   one download per chunk beyond the API call, so that a large `SELECT *` doesn't fail at
   `INLINE`'s 25 MiB. A workspace whose administrator turned external links off then can't run
   anything that returns rows; should C6 fall back to `INLINE` there (results past 25 MiB
   failing), or is that workspace out of scope?
7. **RS7's `handoff` on Databricks.** C6 refuses it, since the external links already hand the
   result over as Arrow files without a bucket. A report that wants Databricks to write Parquet
   to a bucket of its own (`INSERT OVERWRITE DIRECTORY`, or a `COPY INTO` an external location)
   would need a storage credential and an external location an administrator makes; left out
   unless someone asks.
8. **Seen only live:** how each type is written in `JSON_ARRAY` (timestamps, decimals' trailing
   zeros, binary, complex types, `VARIANT`); the status and words of a refused token, an unknown
   warehouse and a cancelled statement; whether a read of a warehouse ever starts it; whether
   Unity Catalog lists `hive_metastore`; what an expired link answers on each cloud; and whether
   `query_tags` is taken by every warehouse type.

### C7 — Amazon Redshift, signed in with AWS

Proposed on 2026-11-25, after C6, and chosen by the user on 2026-11-29 over the others in
[Candidates considered](#candidates-considered-for-c7), with its
[open questions](#c7s-open-questions) answered the same day, and built the same day, C7a to
C7h, without an AWS account: what only Redshift can show waits for the demo note's live checks.
Redshift is AWS's own warehouse, and C1 reached it only halfway: it connects with a database
user's password, browses tables and views through the `svv_all_*` views, and opens their rows
read-only. C7 finishes it: signing in with an AWS profile instead of a password, Redshift's own
table descriptions, materialized views, functions and procedures in the explorer, a time limit
Redshift keeps, and the Redshift Data API, which reaches a cluster in a private network with
nothing but AWS's sign-in.

#### Candidates considered for C7

C0 to C6 left these for later: Redshift's IAM sign-in and its own catalog (C1), Iceberg REST
catalogs (C2), BigQuery's Storage Read API and sessions (C4), a browser sign-in for Snowflake
and Databricks (C5, C6), `hive_metastore` through `SHOW` and an `INLINE` fallback (C6), and the
NoSQL cloud stores, left out "for now". Three of them make a milestone of their own, ranked as
the track ranks services: by provider (AWS, then Google Cloud, then Azure), then by how many
people use them (the [Stack Overflow Developer Survey
2025](https://survey.stackoverflow.co/2025/technology/), share of developers using each, read on
2026-11-25):

1. **Amazon Redshift, finished** (AWS; 2.3 % of developers). Recommended, chosen on
   2026-11-29, and written out below. It is AWS's, so it comes first; it needs no new protocol, only Redshift's
   credentials API and its system views, so it is the cheapest; and every Redshift user DbRover
   already has meets its gaps on the first day (no IAM sign-in, rows that can't be edited,
   materialized views that don't show).
2. **Iceberg catalogs** (AWS first). Iceberg tables listed from a catalog rather than found in
   a bucket's folders, through DuckDB's `ATTACH … (TYPE iceberg)`, as C2's decisions left them:
   AWS Glue's and S3 Tables' Iceberg REST endpoints first, then Google's BigLake metastore, then
   the catalogs on any cloud (Apache Polaris, Unity Catalog's Iceberg endpoint, Lakekeeper). It
   tests best of the three, against an Iceberg REST catalog container and C2's MinIO, but it
   reaches fewest new people: the survey has no row for it, and these tables are already read
   through Athena (C3), Trino, Snowflake, Databricks and C2's folders. Its open risk is signing
   in, since DuckDB signs requests to Glue and S3 Tables with its own `aws` extension, which C2
   decided against.
3. **Cloud Firestore and Azure Cosmos DB** (Google Cloud, then Azure; 5.7 % and 4.6 %). More
   developers use each than Redshift, and each has a local emulator. But they come after AWS
   in the providers' order; they are the NoSQL track's kind of work (a query language beside
   SQL for each, and its document results), as "Left out on purpose" says; each bills by the
   document or request unit, as DynamoDB does, so each needs N5's kind of cost guard; and Cosmos
   DB's MongoDB API already connects through N2's driver. Google Cloud Bigtable isn't in the
   survey's list.

The rest are layers, not milestones, each worth doing when someone asks: a browser sign-in
(Snowflake's and Databricks's OAuth with PKCE, Entra ID's), C6's `hive_metastore` through `SHOW`
and its `INLINE` fallback, Athena's bytes in the history (C3f), BigQuery's sessions, and the
Storage Read API, which C4 reopens only for a large result with no bucket to write it to.

#### What Redshift does, from its documentation

Read from the Amazon Redshift API reference (`GetClusterCredentialsWithIAM`,
`GetClusterCredentials`), the Redshift Serverless API reference (`GetCredentials`), the Redshift
Data API reference (`ExecuteStatement`, `DescribeStatement`, `GetStatementResult`) and its
management guide page, the Database Developer Guide's pages on `SVV_REDSHIFT_COLUMNS`,
`SVV_TABLE_INFO`, `SVV_MV_INFO`, `SVV_REDSHIFT_FUNCTIONS`, `SHOW VIEW`, `SHOW PROCEDURE`,
`statement_timeout` and `SYS_QUERY_HISTORY`, and Redshift Serverless's billing page, on
2026-11-25. Two pages didn't load (the constraints page, and the overview of IAM database
credentials); what is said below from them is marked *to check*. Nothing has been tried against
Redshift, which needs an account; there is no emulator (see
[Testing C7 without an account](#testing-c7-without-an-account)).

| Question | Amazon Redshift |
| --- | --- |
| Signing in as the IAM identity, provisioned | `GetClusterCredentialsWithIAM` with `ClusterIdentifier`, `DbName`, `DurationSeconds` (900 to 3,600, 900 by default) or `CustomDomainName`; answers with `DbUser`, "mapped 1:1" to the caller's IAM identity, `DbPassword` and `Expiration`. Redshift's own API: a query-style request (`Action=…&Version=2012-12-01`) signed with SigV4, answered in XML. |
| Signing in as a database user, provisioned | `GetClusterCredentials` with `DbUser` (required), `AutoCreate`, `DbGroups` (lower case), `DbName` and `DurationSeconds` as above; the user comes back prefixed `IAM:`, or `IAMA:` when `AutoCreate` made it. |
| Signing in, Serverless | `GetCredentials` with `workgroupName` (or `customDomainName`, one of them required), `dbName` and `durationSeconds` (900 to 3,600, 900 by default); answers with `dbUser`, `dbPassword`, `expiration` and `nextRefreshTime`, in JSON. No database user or groups to choose. |
| Using what they answer | An ordinary user and password over PostgreSQL's protocol, which the PostgreSQL driver already sends. The JDBC and ODBC drivers sign in this way (*to check*). |
| The Data API | `ExecuteStatement` with `Sql` (200 KB at most), `ClusterIdentifier` or `WorkgroupName`, `Database`, and a sign-in: the IAM identity, a `DbUser`, or a Secrets Manager `SecretArn`; `Parameters` (named, every value a string, no `NULL`), `ClientToken` (kept 8 hours, so a retried submission runs once), `SessionKeepAliveSeconds` (up to 24 hours) or `SessionId`, `ResultFormat` (`JSON` or `CSV`), `WaitTimeSeconds` (1 to 30). `DescribeStatement` says where it is (`SUBMITTED`, `PICKED`, `STARTED`, `FINISHED`, `ABORTED`, `FAILED`), with `ResultRows`, `ResultSize`, `Duration` (nanoseconds) and `RedshiftQueryId`; `CancelStatement` stops it. |
| The Data API's results | `GetStatementResult`: `ColumnMetadata` (name, type, precision, scale, nullable…) and `Records`, each value a typed field (`{"longValue": 1}`), paged by `NextToken`, with `TotalNumRows`. `GetStatementResultV2` reads `CSV` results in 1 MB chunks, 15 MB a request. A result is kept 24 hours, and one past 500 MB (gzipped) fails. |
| The Data API's sessions | A statement sent with `SessionKeepAliveSeconds` opens a session, and later statements name its `SessionId`; a session lasts 24 hours at most, runs one statement at a time, queues none, and a cluster or workgroup holds 500. A statement runs 24 hours at most. |
| Columns | `SVV_REDSHIFT_COLUMNS`: each column's type, default, nullability, `encoding`, `distkey`, `sortkey` (its place in the sort key, 0 for none) and `remarks`, "visible to all users", each seeing their own. |
| A table's layout | `SVV_TABLE_INFO`: `diststyle`, `sortkey1`, `size` (1 MB blocks), `tbl_rows`, `unsorted`, `stats_off` and more, "visible only to superusers" unless granted, and only for tables with at least one row. |
| Materialized views, functions and procedures | `SVV_MV_INFO` (each one's state and whether it is stale; not its definition, which `SHOW VIEW` gives "including for materialized views"); `SVV_REDSHIFT_FUNCTIONS` (name, kind, arguments, result); `SHOW PROCEDURE` with its arguments, answering its `CREATE OR REPLACE PROCEDURE`. |
| Keys | Primary, unique and foreign keys are informational, not enforced (*to check*). |
| A time limit | `statement_timeout`, in milliseconds, 0 (none) by default, set with `SET`; it covers planning, queueing and running, and with WLM's `max_execution_time` the lower one wins. A statement past it fails with *Query (…) canceled on user's request*. |
| What a statement costs | Serverless: its compute "metered on a per-second basis", 60 seconds at least, a cancelled statement billed for the time it ran, system tables' queries too; a running query stops after 86,399 seconds, and the console can cap a workgroup's RPU-hours. A provisioned cluster bills its nodes by the hour whatever runs. |
| What a statement did | `SYS_QUERY_HISTORY`: elapsed, queueing and running time, rows and bytes returned; no bytes scanned. |
| A local server | None of AWS's: Redshift isn't open source, and nothing runs its SQL. |

#### How the pieces fit

- **Signing in is Redshift's API, then PostgreSQL's protocol.** **AWS IAM** on a Redshift data
  source asks Redshift for a user and password with C0's AWS sign-in (a profile or the default
  chain, and the region), and the PostgreSQL driver signs in with them: as the IAM identity
  (`GetClusterCredentialsWithIAM`) by default, or, on a provisioned cluster, as a database user
  the data source names, with **Create the user** and **Groups** (`GetClusterCredentials`), for
  clusters whose grants are on database users and groups. Serverless signs in only as the IAM
  identity. The calls go through `aws-sdk-redshift` and `aws-sdk-redshiftserverless`, without
  default features and on ring, as the track's decision on AWS's SDKs says. Credentials are asked
  for on every connection, for 900 seconds, and never stored, logged or written to the history,
  as C0d's RDS tokens are; the user they name replaces the data source's for that connection.
- **Known before connecting.** C1 recognises Redshift after connecting, from `version()`.
  Signing in has to know it before, so here the host decides:
  `<cluster>.<id>.<region>.redshift.amazonaws.com` names the cluster and region,
  `<workgroup>.<account>.<region>.redshift-serverless.amazonaws.com` the workgroup. A data source
  reached through a tunnel, a private endpoint or a custom domain names its cluster or workgroup
  (and its custom domain, which both APIs take) in its sign-in:
  `cloud_sign_in = { provider = "aws", profile = "…", region = "…", redshift_cluster = "…" }`.
- **Redshift's own table description.** A table's columns come from `SVV_REDSHIFT_COLUMNS`,
  with their encoding and their place in the distribution and sort keys, and its comment from
  `remarks`; the table's distribution style, sort key, size and rows from `SVV_TABLE_INFO` where
  the user may read it, and otherwise left out, saying why. This replaces the PostgreSQL
  description C1 had to turn off. Redshift doesn't enforce its keys, so an edit by a key it
  doesn't keep unique could change several rows: rows stay read-only unless the user decides
  otherwise (an [open question](#c7s-open-questions)).
- **The rest of the catalog.** A schema gains **materialized views** (marked stale where
  `SVV_MV_INFO` says so, defined by `SHOW VIEW`), **functions** (`SVV_REDSHIFT_FUNCTIONS`, with
  their arguments) and **procedures** (defined by `SHOW PROCEDURE` with their arguments; which
  view lists them across databases is read in C7d). **Found on the server** stays on
  `svv_all_tables`.
- **A time limit Redshift keeps.** The cost guard's **Stop statements after**
  (`stop_after_seconds`, C5's) is sent as `SET statement_timeout` when each connection opens,
  so Redshift stops a statement past it, and DbRover says which limit stopped it. On Serverless
  this bounds the bill; on a provisioned cluster, whose nodes bill by the hour anyway, it bounds
  the queue. A console's own `SET statement_timeout` changes it for that console, as on
  PostgreSQL. Nothing asks before a statement runs: Redshift's `EXPLAIN` gives a plan's cost
  units, not time or money.
- **The Data API, for a cluster with no route to it.** Clusters often sit in a private network
  that only an SSH tunnel reaches today. The Data API reaches them over AWS's HTTPS with the AWS
  sign-in alone, so a Redshift data source can **Connect through** the network (PostgreSQL's
  protocol, as now) or the Data API. The second is a `dbrover-driver-redshift` crate on
  `aws-sdk-redshiftdata`, implementing C0's `JobService`: `ExecuteStatement` with DbRover's own
  `ClientToken`, `DescribeStatement` polled, `GetStatementResult` paged, `CancelStatement`.
  Each console keeps one Data API session (`SessionKeepAliveSeconds`, then its `SessionId`), so
  `SET`, temporary tables and transactions last between its statements, as they do over the
  network; a session runs one statement at a time, as a console does. The catalog's queries are
  C1d's and C7's own, moved into one module both paths send. Values arrive typed and are shown
  as text, `DECIMAL` from its string.
- **Rows as text.** Neither path answers in Arrow. A report's large result would reach DuckDB
  as Parquet through RS7's handoff, with Redshift's `UNLOAD … FORMAT PARQUET` to S3 through an
  IAM role the cluster holds, as Athena's `UNLOAD` and Snowflake's `COPY INTO` do; whether that
  belongs in C7 is an [open question](#c7s-open-questions).

#### Testing C7 without an account

- **AWS's calls, replayed on `127.0.0.1`.** Athena's replay server answers the JSON calls
  (Redshift Serverless's `GetCredentials`, the Data API) from files of exchanges; it learns
  Redshift's query-style calls, matched by the form's `Action` and answered in XML. The files are
  written from the API references, since there is no account to record from; what they don't
  show (the user name `GetClusterCredentialsWithIAM` gives a role, an error's words, how the Data
  API writes a date, a timestamp or a `SUPER`) is listed beside them for the live check.
- **Signing in end to end.** On the PostgreSQL test server, a user named as Redshift names them
  (`IAM:dbrover`), whose password the replayed `GetClusterCredentialsWithIAM` hands out: a data
  source naming its cluster connects with it, and asks again on its next connection.
- **The catalog on stand-in views.** C1d's stand-in `svv_*` views gain `SVV_REDSHIFT_COLUMNS`,
  `SVV_TABLE_INFO`, `SVV_MV_INFO` and `SVV_REDSHIFT_FUNCTIONS`, made from `information_schema`
  in a schema of the test database, so the queries and the tree are tried. `SHOW VIEW` and `SHOW
  PROCEDURE` are Redshift's alone, and are tried by hand.
- **The time limit on PostgreSQL.** `statement_timeout` is PostgreSQL's too, in the same unit,
  so a `pg_sleep` past a one-second limit is stopped on the test server; DbRover's explanation
  reads both servers' messages.
- **The Data API against the stand-in.** Besides the replayed exchanges, a test server answers
  the Data API by running each statement on the PostgreSQL test server's stand-in views, so the
  conformance walk goes through the Data API path too.
- **A live test the user runs.** An `#[ignore]`d test runs the scenarios against Redshift when
  `DBROVER_TEST_REDSHIFT_LIVE` names a profile, a region and a cluster or workgroup, over
  Redshift's sample data; a Serverless workgroup at its smallest capacity is enough, and CI
  never sets it. Nothing reads the machine's `~/.aws` otherwise.

#### Layers

Each layer is one pull request in a stack, useful and tested on its own, with no AWS account.

- **C7a — Plan:** this section, the candidates, and the roadmap's entry in layers; once the
  open questions are answered, C7's rows in [Decisions](#decisions) and [Risks](#risks).
- **C7b — Redshift's IAM sign-in** (built): **AWS IAM** on a Redshift data source, as the IAM
  identity or a database user, provisioned or Serverless, with the cluster or workgroup from the
  host or the sign-in's settings.
  **Exit:** replayed, each of the three calls is sent with the cluster or workgroup, database
  and region, and its user and password reach the driver; on the PostgreSQL test server a data
  source naming its cluster signs in with them and asks again on its next connection; a host
  that names no cluster, with none set, is an error that says to set one; the sign-in
  round-trips through `data_sources.toml`, and no type that holds a password prints it.
- **C7c — Redshift's table description** (built): columns with encoding, distribution and sort
  keys and comments; the table's layout where `SVV_TABLE_INFO` can be read.
  **Exit:** on the stand-in views, a table's description shows its sort key's columns in order
  and its distribution key; a user who can't read `SVV_TABLE_INFO` gets the columns and a line
  saying why the layout is missing.
- **C7d — Materialized views, functions and procedures** (built): three folders more in a
  schema, with **Show definition**.
  **Exit:** on the stand-in views, the conformance walk visits a materialized view (one stale),
  a function and a procedure; **Show definition** sends `SHOW VIEW` and `SHOW PROCEDURE` with
  the procedure's arguments.
- **C7e — The time limit** (built): **Stop statements after** on Redshift, sent as
  `statement_timeout` when each connection opens; Redshift's message explained.
  **Exit:** on the PostgreSQL test server, a data source with a one-second limit has a
  two-second `pg_sleep` stopped, saying which limit stopped it; one without a limit sends none.
- **C7f — The Data API** (built): **Connect through** the Data API; the
  `dbrover-driver-redshift` crate on `JobService`, a session per console, typed values as text,
  the catalog's queries shared with the network path.
  **Exit:** replayed, a statement is submitted with DbRover's `ClientToken`, polled to
  `FINISHED`, paged over three pages with `NULL` and empty text apart; a failure's message
  reaches the console; cancel stops it by its id; a console's second statement names the first's
  session. Against the stand-in, the conformance walk passes.
- **C7g — Redshift in the data source dialog** (built): **AWS IAM**'s rows for Redshift (cluster
  or workgroup, IAM identity or database user, groups), **Connect through**, **Stop statements
  after**, and the MCP server's read-only mode with an MCP profile.
  **Exit:** a kittest adds a Serverless data source signed in with AWS IAM through the Data
  API, and a provisioned one as a database user, each saving as typed.
- **C7h — Manual, demo note and the exit** (built): the **Amazon Redshift** section of the
  manual's Amazon Web Services page rewritten, the C7 demo note in the roadmap with the live
  checks, and the exit test.

**Exit:** Redshift tested in CI with replayed exchanges and stand-in views, in one test that
goes through the whole of C7: a data source signs in with AWS IAM and no password, describes a
table with its sort key, lists a materialized view and a procedure, has a statement past its time
limit stopped, and runs a console through the Data API. Tried live by the user: the demo note's
list, and the ignored live test.

Built differently from the plan, on 2026-11-29:

- **Connect through** is a setting of the AWS IAM sign-in's `redshift` settings
  (`connect_through = "data-api"`), not an engine of its own: a data source through the Data API
  stays a PostgreSQL one, its cluster or workgroup read as C7b reads it, so switching paths
  keeps every other setting. `dbrover-driver-redshift` serves it.
- The Data API takes a database user but no groups, so **Groups** and **Create the user** apply
  over the network only. It sends nothing when it connects, since Serverless bills every
  statement a minute at least; Test connection runs `SELECT 1`.
- Procedures come from `SVV_REDSHIFT_FUNCTIONS`, which lists every database's routines, told
  apart by `function_type`.
- `stop_after_seconds` is a setting of every PostgreSQL data source, which `statement_timeout`
  keeps on PostgreSQL too; the dialog offers it on Redshift only.
- A Redshift data source signed in with AWS IAM has an **MCP profile**, an AWS profile, as its
  MCP login, and Redshift's preset offers AWS IAM beside the password.
- Athena's replay server moved to `dbrover-cloud`, which Redshift's tests share; it reads
  Redshift's query protocol, and answers a stand-in's computed answers too.
- No custom domain is offered: a data source on one names its cluster or workgroup.

#### C7's open questions

All answered on 2026-11-29; the user took the recommended answer to each ("Use the defaults").

1. **The scope.** Answered on 2026-11-29: Redshift ("Yes, Redshift"), over Iceberg catalogs and
   Firestore and Cosmos DB (see [Candidates considered](#candidates-considered-for-c7)), though
   those two are used by more developers than Redshift (5.7 % and 4.6 % against 2.3 %).
2. **The Data API in C7, or later.** It is a driver of its own (C7f) and the largest layer;
   C7 is useful without it, since an SSH tunnel reaches a private cluster today.
   Answered 2026-11-29: in C7, as C7f; it is the only way to reach a cluster in a private
   network with the AWS sign-in alone.
3. **Editing rows.** Redshift doesn't enforce keys, so an edit by a primary key could change
   several rows. Keep tables read-only, or allow edits by a key, checking that each changed one
   row and rolling back otherwise?
   Answered 2026-11-29: tables stay read-only; C7c describes them without offering edits.
4. **The default time limit.** 10 minutes for a new Serverless data source, as for Snowflake and
   Databricks; none for a provisioned cluster, whose bill a limit doesn't change?
   Answered 2026-11-29: 10 minutes for a new Serverless data source, none for a provisioned
   cluster.
5. **Which sign-in is the default** on a provisioned cluster: the IAM identity
   (`GetClusterCredentialsWithIAM`), or a database user with groups (`GetClusterCredentials`),
   which older setups use.
   Answered 2026-11-29: the IAM identity; a database user with groups is the other choice.
6. **RS7's handoff through `UNLOAD`.** A small layer for reports' large results, as C5h was,
   if a report needs it; it needs an IAM role on the cluster that can write the bucket.
   Answered 2026-11-29: not in C7; reports read Redshift's rows as text until a report needs
   more.
7. **The object helpers' Redshift DDL** (`DISTKEY`, `SORTKEY`, `ENCODE`) stays out, as for
   BigQuery, Snowflake and Databricks, unless asked for.
   Answered 2026-11-29: it stays out.
8. **Seen only live:** the user name a role gets from `GetClusterCredentialsWithIAM`; whether a
   connection outlives its credentials' expiry, as RDS's do; the words of a refused sign-in and
   of a statement past its limit; how the Data API writes dates, timestamps, `DECIMAL` and
   `SUPER`; and `SHOW VIEW`'s answer for a materialized view.
   Answered 2026-11-29: listed in C7's demo note as live checks, with the ignored live test
   (`DBROVER_TEST_REDSHIFT_LIVE`); until someone runs them, DbRover goes by the documentation.

## Decisions

Proposed defaults; each is confirmed when its milestone starts.

| Question | Proposed | Consequence |
| --- | --- | --- |
| Which provider first | **AWS, then Google Cloud, then Azure.** Settled on 2026-10-28, not only proposed. | Each milestone builds and tries AWS's services first, and Athena moves ahead of the warehouses that run on any cloud. Azure's services come last in each milestone, but its SQL Server-protocol warehouses (Synapse, Fabric) join C1 instead of waiting for a driver of their own. |
| How DbRover gets cloud credentials | **From the provider's own sign-in on the machine first:** AWS profiles and SSO cache, Google Application Default Credentials, Azure CLI's sign-in, read or invoked (`aws`, `gcloud`, `az`) without a shell. A browser OAuth flow later, for warehouses that need it. | Uses the login people already have, and no cloud secret ever lives in DbRover's files. Users without the CLIs need them installed, or a key file. |
| Cloud SDKs | **No full SDKs,** except AWS's: small HTTP clients on the hyper and rustls stack the ClickHouse driver already uses for Google Cloud and Azure. For AWS, `aws-config` and each service's SDK crate, without default features and on ring, agreed on 2026-11-01 for DynamoDB (N5), which measures what it costs. | AWS's credential chain (SSO, `aws login`, roles, refreshing) is AWS's own code, not DbRover's. The cost in build time and download is in [N5](nosql.md#n5--dynamodb); each later AWS service adds its own SDK crate. |
| Warehouse protocols | **Their HTTPS APIs** (Snowflake SQL API, BigQuery REST, Databricks Statement Execution, Trino HTTP), not ODBC or JDBC. | Pure Rust, no drivers to install, works through proxies; some services' fastest result paths (BigQuery's Storage Read API, Arrow Flight) come later if needed. |
| Testing services with no container | **Recorded HTTP exchanges replayed by a fake server in CI**, plus live tests run by hand (or nightly) with credentials kept in repository secrets. | Every pull request stays fast and needs no cloud account; the live tests catch API drift. |
| DuckDB extensions | **Downloaded by DuckDB on first use**, signed by DuckDB, rather than compiled in. | Downloads stay the same size; the first use of S3 or Iceberg needs network access. |
| What runs without asking | **Nothing that scans a whole table** on a data source with a cost limit: no row counts, **Open data** with a `LIMIT`, export and import asking first. | A few conveniences are slower to reach on warehouses, in exchange for no surprise bills. |

C0's own decisions, taken on 2026-11-02 when it started; each can be overturned in review.

| Question | Chosen | Consequence |
| --- | --- | --- |
| How Google Cloud signs in | **Application Default Credentials, read by DbRover** for the two kinds `gcloud` and the console write (a user's refresh token, a service account's key), not by running `gcloud`. | Works with only a key file and no `gcloud` installed, as Google's libraries do. Workload identity federation, impersonation and a VM's metadata server are refused by name until someone needs them. |
| How Entra ID signs in | **The Azure CLI's or the Azure Developer CLI's own sign-in, asked for a token** by running `az` or `azd` without a shell, not by reading their token caches. | The caches are encrypted on Windows and macOS and their format is the CLI's own; running the program is what Azure's own libraries do. Users need `az` or `azd` signed in; managed identity and a browser sign-in come later. |
| Where a cloud sign-in goes in a data source | **In the server's settings, in place of the password**, beside W9's password command and exclusive of it: `cloud_sign_in = { provider = "aws", profile = "…", region = "…" }`. | The token is the password the driver already sends, so PostgreSQL and MySQL need no change; only SQL Server's Entra token takes TDS's own path. |
| When a token is fetched | **On every connection**, from a cache that refreshes it five minutes before it expires; RDS tokens are made on the machine each time. | A connection lasts past its token, as the databases allow; reconnecting signs in afresh. |
| The cost guard's limit | **A byte limit beside N5's whole-table switch,** in the engine's own settings as N5's switch is; a time budget waits for Snowflake and Databricks (C5, C6), which bill by time and have their own statement timeouts to set. | One judging function for every estimate; the limit has no field in the dialog until an engine estimates bytes. |
| Jobs | **One `JobService` interface and one `JobCursor`**, polling with a growing pause (0.1 s doubling to 2 s), rather than each warehouse driver writing its own loop. | C3 to C6 implement four calls each; the engine and the console see an ordinary cursor and a progress handle. |
| Searching a catalog | **A search on the server, a hundred matches at most, shown apart from the tree** under **Found on the server**, rather than expanding the tree to each match. | Nothing loads that wasn't asked for; a match is usable at once without loading its parents' levels. |

C1's own decisions, taken on 2026-11-03 when it started; each can be overturned in review.

| Question | Chosen | Consequence |
| --- | --- | --- |
| How a service is recognised | **By the driver, from what the server says** (`version()`, `SERVERPROPERTY('EngineEdition')`), with the host name only to tell Fabric from a Synapse serverless pool. Presets fill in the dialog and are not saved. | A tunnel, a private endpoint or a custom host name changes nothing; the dialog shows the service from the host, and an unrecognised host is just its engine. |
| Poolers | **Unnamed statements for everything the driver asks, always,** rather than a setting that says a pooler is there. | One code path whether or not a pooler is there, and one round trip fewer per catalog query; nothing for the user to get wrong. A user's own `SET` still lands on whichever server connection the pooler picks, as with any client, and the manual says so. |
| Redshift's catalog | **The `svv_all_*` views,** not `pg_catalog`. | External tables and late-binding views show up; Redshift's materialized views, functions and object helpers come later. |
| Redshift's sign-in | **A password in C1.** C0d's RDS token doesn't sign in to Redshift, which hands out temporary credentials through its own API (`GetClusterCredentials`, Serverless's `GetCredentials`) instead; that needs a signed request to Redshift and is left for later. | Redshift users with IAM users only can use W9's password command meanwhile, or wait for that follow-up. |
| Synapse and Fabric | **The SQL Server driver, narrowed by a capability table** per warehouse from Microsoft's documentation, rather than a driver of their own. | The same TDS, sign-in and grid; a view or DDL form the table wrongly allows fails with the server's own message. |
| TLS in presets | **`verify-full` where the service's certificate chains to a public authority** (Azure, Redshift, Neon, ClickHouse Cloud), **`require` where it is the provider's own** (RDS, Cloud SQL, Supabase), with the CA file to download named in the manual. | Presets connect on the first try; checking the server's name on RDS, Cloud SQL and Supabase is one file away. |
| Testing | **Stand-ins only** (PgBouncer, views imitating Redshift's, SQL Server with a warehouse forced), and a list of live checks in the demo note. | CI needs no account; what only the services show waits for the user's own accounts. |

C2's own decisions, taken on 2026-11-04 when it started; each can be overturned in review.

| Question | Chosen | Consequence |
| --- | --- | --- |
| A data source of its own, or a DuckDB option | **An optional bucket on a DuckDB data source**, in a file, in memory or on MotherDuck, rather than a new kind of data source. | A query joins a bucket's files with the database's tables, and everything DuckDB data sources have (the console, the grid, exports, reports, the MCP server) works unchanged. One bucket per data source; two buckets are two data sources, or a second secret made in a console. |
| How DuckDB is linked | **Unchanged:** the prebuilt library (`docs/duckdb-prebuilt.md`) in CI and the release, compiled locally, with the extensions downloaded on first use (the proposed default above, confirmed). | Downloads stay the size they are; the first S3, Iceberg or Delta query needs the network once per DuckDB version. Compiling `httpfs` and the others in would add a C++ build and their own dependencies (curl, OpenSSL, the Azure SDK, delta-kernel in Rust) to every build. |
| Where extensions are kept | **DuckDB's own folder,** `~/.duckdb/extensions/<version>/<platform>`, shared with DuckDB's other clients. | An extension one installed is the other's too; DbRover adds no folder of its own. The report's DuckDB (RP2) still never downloads one. |
| Offline | **The statement fails with DuckDB's own error, and DbRover says what it means:** which extension, that it is downloaded once, and how to install it from a file. Connecting doesn't fail when the bucket's secret can't be made for that reason; it is made again before the next statement. | A DuckDB file with a bucket still opens on a plane; its local tables work. |
| Extensions under read-only and cost guards | **Downloading stays allowed:** it changes no data and costs nothing on the user's bill. `INSTALL`, `LOAD`, `CREATE SECRET`, `ATTACH` and `COPY` stay refused on read-only data sources and in read-only MCP projects, as W11 classifies them; a `SELECT` that needs an extension still loads it. No setting. | A read-only data source reads its bucket. An administrator who wants no downloads at all sets DuckDB's `autoinstall_known_extensions` off in a console; a setting for it can follow if asked for. |
| Cost | **No byte limit for buckets in C2.** DuckDB doesn't estimate what a statement reads, and object storage bills requests and transfer rather than scans; the explorer's own actions read a listing, a file's footer, or a page of rows. | A query over `**/*.parquet` reads what it reads, as in DuckDB's own client. An estimate from the listing's sizes could feed C0's byte limit later. |
| Credentials for DuckDB | **Temporary secrets made by DbRover from C0's sign-ins,** never DuckDB's own credential chains (the `aws` extension, `PROVIDER credential_chain`), and persistent secrets off. | One sign-in code path for databases and buckets; no 20 MB `aws` extension to download; nothing written to disk; tokens refreshed by DbRover before they expire. |
| Listing a bucket | **DbRover's own requests with a delimiter,** a level and a thousand keys at a time, rather than DuckDB's `glob`. Signed S3 requests may go over plain HTTP, as DuckDB's do, since a signature doesn't reveal the secret; a bearer token goes only over HTTPS, or to this machine. | A bucket of millions of keys browses as fast as a small one. Three small clients to keep, one per provider's API. |
| Iceberg without a catalog | **The newest `*.metadata.json` in the table's `metadata/` folder,** found by listing it, rather than DuckDB's version guessing. | Tables written by any catalog open; a table whose metadata folder holds many thousands of files takes a request per thousand to open. Iceberg REST catalogs (Glue, Polaris, S3 Tables) come later, through DuckDB's `ATTACH … (TYPE iceberg)`. |
| S3 stand-in | **MinIO, as the `pgsty/minio` build,** pinned to a release, since MinIO's own images are gone from Docker Hub and Quay. | The server the plan named, maintained by a third party; swapping in another S3-compatible server (versitygw, SeaweedFS) changes only the compose file. |

C3's own decisions, taken on 2026-11-05 when it started; each can be overturned in review.

| Question | Chosen | Consequence |
| --- | --- | --- |
| RS6 before C3 | **Not needed: C3 delivers rows as text,** through `next_page` as every engine does, and RS6's `next_batch` comes later with a default that C3's cursors keep. RS6 moves to before C5 and C6. | C3 starts now, as the user chose. Athena's and Trino's APIs answer in text anyway; their fast path for large results is a file in a bucket, which is RS7's handoff. |
| Athena's client | **`aws-sdk-athena`,** without default features and on ring, beside DynamoDB's SDK crate, as C0's decision on AWS's SDKs says. Glue's own SDK crate isn't needed: Athena's API lists the Glue Data Catalog's databases and tables itself. | AWS's signing, retries and credential refresh are AWS's code. One SDK crate more to build (measured in C3c); federated catalogs come for free. |
| Athena on jobs | **`JobService`,** so `Jobs` polls with C0f's growing pause and gives the cursor, cancel and progress. | Athena's driver is its four calls and its catalog. A poll every two seconds at most is also how often the byte limit is checked. |
| Trino's cursor | **Its own, following `nextUri` as pages are asked for,** not `JobService`, since a Trino query ends only once its result is read. | A result is read only as far as the console pages; an abandoned cursor is cancelled with `DELETE`, as the protocol asks. |
| Athena's byte limit | **The data source's limit acts as the workgroup's per-query cutoff when the workgroup has none,** stopping a query at the poll that finds it past the limit. The workgroup's own cutoff, when set, wins. No estimate before running: `EXPLAIN (TYPE IO)` estimates only from table statistics, which Glue tables seldom have. | A limit that holds without changing the workgroup (DbRover never writes to AWS's settings). It overshoots by up to a poll's worth of scanning, billed; the manual says to set the workgroup's limit for an exact one. BigQuery's dry run (C4) will ask before instead, under the same setting. |
| Checking Athena statements as they are typed | **Not done:** Athena can only check a statement by running one (`EXPLAIN` is a query in the workgroup's history, with a second or more of polling), so `validate` answers `None` and the syntax check alone runs as the user types. Trino checks with `EXPLAIN (TYPE VALIDATE)`. | No query history filling with checks; Athena's own errors show when the statement runs. |
| Athena's header row | **Dropped when the first row of a `SELECT`'s first page equals the column names,** as PyAthena does, since Athena marks it nowhere. | A query whose first real row equals its column names loses it; the live check confirms which statements have the header. |
| Testing Athena | **Exchanges written from Athena's API reference, replayed by a server on `127.0.0.1`,** and an ignored test the user runs against real Athena. There is no account here to record from, and no free emulator that runs SQL. | CI covers DbRover's requests and its reading of documented answers; what only Athena shows waits for the live run, which the demo note lists. |
| Trino in CI | **Its container nightly, under the compose file's `nightly` profile,** with a small server on `127.0.0.1` answering the protocol on every pull request. | Pull requests stay as fast as they are; a change that breaks the real protocol shows the next morning rather than on the pull request. |
| Presto and Starburst | **One driver, with Presto's header spelling as a setting** (`protocol = "presto"`), and Starburst Galaxy as one of C1's services. | Presto's and Starburst's servers aren't in CI: their headers and preset are tested, and connecting is tried by hand. |
| Read-only and MCP | **Statements classified before they are sent** (W11's check), as for MotherDuck: neither service has a read-only session to open. An MCP login is another AWS profile for Athena, as for DynamoDB, and another user for Trino. | IAM policies and Trino's access control remain what really limits a login. |

C4's own decisions, taken on 2026-11-08 when it started; each can be overturned in review.

| Question | Chosen | Consequence |
| --- | --- | --- |
| BigQuery's API | **REST, `bigquery/v2`, over DbRover's own hyper and rustls client,** with no Google SDK (the track's decision on SDKs). `jobs.insert` and `jobs.getQueryResults`, not the Storage Read API. | No gRPC or protocol buffers in the build; results come as JSON text a page at a time. Large results for reports wait for RS6 and RS7. |
| BigQuery on jobs | **`JobService`,** with DbRover's own job ids and each job's location kept for the calls after it. `jobs.query` isn't used yet. | Cancel and progress come with `Jobs`, as for Athena; a retried insert never runs a query twice. Short queries take a poll more than `jobs.query` would (about a tenth of a second). |
| The byte limit | **Asked about before running, from a dry run, and kept to by BigQuery through `maximumBytesBilled`** on every job, except one the user let through after seeing its estimate. | A statement over the limit never runs unasked, and one the dry run underestimated is refused by BigQuery unbilled. A statement let through is billed what it scans, which the question showed; one whose estimate is a lower bound says so in the question. |
| Checking statements as they are typed | **The dry run,** which is free and leaves no job in the project's history, and whose bytes show under the editor. | One request per pause in typing, as PostgreSQL's prepare is; the estimate is in sight before running. Dry runs count against BigQuery's API request quota (far above a person's typing). |
| A default limit | **1 GB for a new BigQuery data source,** in the dialog, which the user can clear. | A `SELECT *` over a large public table asks first. Data sources whose file has no `ask_above_bytes` have no limit, as before. |
| **Open data** | **`tabledata.list`, free, for a table,** behind the console's ordinary ``SELECT * FROM `p.d.t` LIMIT 1000``, which the driver recognises in that exact shape. Views, materialized views and external tables run the query. | Browsing a table costs nothing, as in BigQuery's console. The rows are BigQuery's first in storage order, which `LIMIT` without `ORDER BY` allows; any change to the statement makes it a billed query again. |
| Sessions | **None in C4:** each statement is its own job. | `CREATE TEMP TABLE`, `DECLARE` and `BEGIN TRANSACTION` fail with BigQuery's own error outside a script run as one statement; a console's statements can't share them. BigQuery's sessions (`createSession`) can come later, when someone needs them. |
| Which projects show | **The data source's project, then the projects it names to show, then `projects.list`.** | Public datasets (`bigquery-public-data`) can be browsed by naming their project, since `projects.list` never lists them. |
| Testing | **Exchanges written from the REST reference, replayed on `127.0.0.1` on every pull request; the emulator nightly for the catalog and paging; an ignored live test for the user.** The emulator isn't the conformance suite's proof: it runs dry runs, ignores the byte limit, finishes jobs at once and words errors its own way. | Pull requests stay as fast as they are and need no account. The nightly job adds about 10 seconds and a small crate's build. What only BigQuery shows waits for the live run, which the demo note lists. |

C5's own decisions, taken on 2026-11-23 when it started; each can be overturned in review.

| Question | Chosen | Consequence |
| --- | --- | --- |
| Snowflake's API | **The SQL API (`/api/v2/statements`), over DbRover's own hyper and rustls client,** not the connectors' private protocol, ODBC or JDBC. | Documented, stable, pure Rust. Results come as JSON text: no Arrow, so RS6's batches aren't used for Snowflake, and large results go through RS7's handoff. |
| Snowflake on jobs | **`JobService`, always `async=true`, with DbRover's `requestId`** and `retry=true` when a submit is sent again. | Cancel and progress come with `Jobs`; a short statement takes a poll more than the 45-second wait would; a retried submit never runs twice. |
| Sign-in | **A key pair (DbRover signs the JWT), a programmatic access token, or an OAuth token from a command.** Encrypted PKCS #8 keys with AES; DES3 refused. No browser sign-in in C5. | No password sign-in, which the SQL API doesn't take. Users of SSO through a browser use a key pair or a token until a browser layer comes. |
| Sessions | **None in Snowflake; the context (warehouse, role, database, schema) kept by each connection,** changed by a console's `USE`, sent with every statement. | Each console has its own warehouse and role. Transactions, `ALTER SESSION`, variables and temporary tables don't last past their statement, and fail with Snowflake's error and DbRover's explanation. |
| The cost guard | **A time limit, `stop_after_seconds`, sent as each statement's `timeout`,** 10 minutes for a new data source; no estimate before running, no byte limit. | Snowflake stops a runaway statement itself and bills its warehouse until then. Nothing asks before a statement, since nothing says how long one will take. |
| What runs without asking | **Only `SHOW` commands:** the explorer, **Show definition** (a view's text, a table's `CREATE TABLE` written from its columns), **Found on the server** and Test connection. | Browsing never resumes a suspended warehouse or costs a credit. **Open data** is a `SELECT … LIMIT 1000`, which resumes it and bills its minute. |
| Checking statements as they are typed | **The syntax check only;** no `EXPLAIN`. | No cloud services compile per pause in typing; Snowflake's own errors show when the statement runs. An open question for the user. |
| Large results for reports | **RS7's handoff as `COPY INTO '<folder>' … FILE_FORMAT = (TYPE = PARQUET)`, through a storage integration the data source names.** | Reports read Snowflake's large results as Parquet, in parallel; an administrator must create the integration, which DbRover never does. |
| Testing | **Exchanges written from the SQL API's reference, replayed on `127.0.0.1` on every pull request, and an ignored live test for the user.** No emulator: `fakesnow` serves only the connectors' protocol. | CI needs no account; what only Snowflake shows waits for the live run, which the demo note lists. |

C6's own decisions, taken on 2026-11-24 when it started; each can be overturned in review.

| Question | Chosen | Consequence |
| --- | --- | --- |
| Databricks's API | **The Statement Execution API (`/api/2.0/sql/statements`) and Unity Catalog's REST API, as the reference documents them,** over DbRover's own hyper and rustls client; not ODBC, JDBC, Thrift, nor the endpoints only Databricks's connector uses (sessions, `LZ4_FRAME`, `DELETE`). | Documented, pure Rust. No session: each statement carries its catalog and schema, and nothing set in one lasts to the next. |
| Databricks on jobs | **`JobService`, with `wait_timeout` `0s`,** sent again only on 429 and 503. | Cancel and progress come with `Jobs`; a short statement takes a poll more than a waiting request would. A submission whose answer was lost isn't sent again, since the API has no request id to keep it from running twice. |
| Sign-in | **A personal access token, a service principal's OAuth secret, the Databricks CLI's sign-in, or the Azure CLI's.** No browser sign-in of DbRover's own in C6. | A user signs in through the browser with `databricks auth login`, and DbRover holds no refresh token. |
| Sessions | **None; the catalog and schema kept by each connection,** changed by a console's `USE`. What needs a session (`SET`, `RESET`, `DECLARE`, temporary objects, transactions) is refused before it is sent. | Each console has its own catalog and schema; nothing answers as if it worked and is then lost. An open question for the user. |
| Results in the console | **`JSON_ARRAY` through external links,** not `INLINE`. | No result fails at 25 MiB; every chunk is one download more. Values are Databricks's own text. |
| Results for reports | **`ARROW_STREAM` through external links,** as RS6's batches. RS7's `handoff` refused on Databricks. | Reports load Databricks's results as Arrow, in parallel, with nothing for an administrator to set up and nothing left to delete. |
| The cost guard | **The time limit, `stop_after_seconds`, kept by DbRover cancelling at the poll past it,** 10 minutes for a new data source; no estimate before running, no byte limit. | A runaway statement stops within about two seconds of its limit, billed until then. Databricks's own `STATEMENT_TIMEOUT` still applies beside it. |
| What runs without asking | **Only Unity Catalog's and the warehouses' REST APIs:** the explorer, **Show definition**, **Found on the server** and Test connection. | Browsing never starts a stopped warehouse. **Open data** is a `SELECT … LIMIT 1000`, which does; so does Explain report's `EXPLAIN COST`. |
| Checking statements as they are typed | **The syntax check only;** no `EXPLAIN`. | Typing never starts a warehouse; Databricks's own errors show when the statement runs. |
| Testing | **Exchanges written from the reference, replayed on `127.0.0.1` on every pull request, external links and Arrow chunks included, and an ignored live test for the user.** No emulator. | CI needs no workspace; what only Databricks shows waits for the live run, which the demo note lists. |

C7's own decisions, taken on 2026-11-29 when it started; each can be overturned in review.

| Question | Chosen | Consequence |
| --- | --- | --- |
| How Redshift signs in with AWS | **Redshift's credentials API, then PostgreSQL's protocol:** `GetClusterCredentialsWithIAM` by default, `GetClusterCredentials` as a named database user with groups, Serverless's `GetCredentials`, through `aws-sdk-redshift` and `aws-sdk-redshiftserverless` on ring, asked for on every connection for 900 seconds. | No password is kept; the PostgreSQL driver is unchanged. Two SDK crates more to build. |
| Which cluster or workgroup | **Read from the host** (`*.redshift.amazonaws.com`, `*.redshift-serverless.amazonaws.com`), or named in the sign-in for a tunnel, a private endpoint or a custom domain. | Most data sources need nothing more than **AWS IAM**; one reached any other way says which cluster to ask for. |
| Editing rows | **Read-only,** as C1 left them. | Redshift's keys aren't enforced, so no edit can change rows the user didn't mean to. |
| The time limit | **`stop_after_seconds` sent as `SET statement_timeout`** when each connection opens: 10 minutes for a new Serverless data source, none for a provisioned cluster. | Redshift stops the statement itself, on either path; nothing is estimated before running. |
| The Data API | **In C7, as `dbrover-driver-redshift` on `JobService`,** a Data API session per console, values shown as text. | A private cluster is reached without a tunnel; a statement takes a poll more than over the network. |
| Large results for reports | **No `UNLOAD` handoff in C7;** rows as text. | Reports on Redshift read as every text engine does; a handoff waits for a report that needs it. |
| Redshift's DDL in the object helpers | **Left out,** as for BigQuery, Snowflake and Databricks. | `DISTKEY`, `SORTKEY` and `ENCODE` are written by hand in a console. |
| Testing | **AWS's calls replayed on `127.0.0.1`, the catalog on stand-in views in the PostgreSQL test server, the Data API through a test server that runs on it, and an ignored live test for the user.** | CI needs no account; what only Redshift shows waits for the live run, which the demo note lists. |

## Risks

- **Surprise bills.** A missed automatic query on a large table costs the user money. Every
  automatic statement goes through one place that checks the data source's cost guard, with a
  test per engine.
- **APIs that change.** Cloud APIs version and deprecate on their own schedules. Recorded
  exchanges pin the behaviour tested; the live tests show when they drift.
- **CI time.** New containers (MinIO, Trino) add to the Linux job; anything over a minute or two
  moves to a nightly job, as [More databases](databases.md#risks) plans for large engines.
- **Accounts to test with.** Some services need a paid account to try at all. A milestone ships
  only what was tried against the real service, and says what wasn't.
- **Tokens in the wrong place.** A token is a password for its lifetime. It lives in memory only,
  in the type that never prints its secret, and is never put in an error message, the log, a
  file or the history; a test checks the `Debug` of every type that holds one.
- **Sign-ins that can't be tried here.** C0 is built with stand-ins and no cloud account. What
  only the real services can show (RDS's and Cloud SQL's IAM users, Azure Database's Entra
  sign-in, MySQL's cleartext plugin over TLS for RDS) is listed in C0's demo note for the user
  to try before release.
- **Stand-ins that differ from the service.** PgBouncer isn't Supavisor, PostgreSQL views
  aren't Redshift's, and SQL Server with a warehouse forced isn't Synapse or Fabric. Each
  stand-in shows DbRover's own queries are well formed and avoid what the service lacks; only
  the services show the rest, and C1's demo note lists each one to try.
- **Redshift without an account.** C7 is built from AWS's references alone: the user name a
  role signs in as, the words of a refused sign-in and of a statement past its limit, and how
  the Data API writes dates, `DECIMAL` and `SUPER` are guesses until C7's demo note is tried
  live, and the manual says so.
- **Catalog differences documented wrongly or changing.** Synapse's and Fabric's supported
  views and DDL change often (Fabric is young). The capability table is one place to correct,
  and anything it wrongly allows fails with the warehouse's own error rather than silently.
- **Extensions DbRover doesn't build.** `httpfs`, `iceberg`, `delta` and `azure` are DuckDB's,
  downloaded at run time: a DuckDB release that changes one changes DbRover's behaviour
  without a DbRover release, and an extension that isn't published for a platform yet
  (as happens for a few days after a DuckDB release) fails there. The extension's version is
  tied to DuckDB's, which DbRover pins, and C2's tests on MinIO run on every pull request.
- **Secrets in DuckDB's memory.** A temporary secret lives in the connection's DuckDB, where a
  console or an MCP client could read it if DuckDB let it: `duckdb_secrets()` redacts it, and
  neither `allow_unredacted_secrets` nor `allow_persistent_secrets` can be turned on while
  DuckDB runs (tried: *Cannot change allow_unredacted_secrets setting while database is
  running*). An error making the secret is reported without the statement, which holds it.
- **Stand-ins for buckets.** MinIO, fake-gcs-server and documented XML answers aren't S3,
  Google Cloud Storage and Azure. C2's demo note lists what to try with real accounts.
- **Athena's answers written from its documentation.** The replayed exchanges show DbRover's
  requests are well formed and that it reads AWS's documented answers, not that real Athena
  answers that way: the header row, errors' text, and whether bytes scanned grow while a query
  runs are unknown until the live run. The ignored live test and the demo note's list are how
  the user finds out, and the exchanges are corrected from what they show.
- **A byte limit that overshoots.** DbRover's limit for Athena stops a query at a poll, up to
  two seconds after it passes, and Athena bills what it scanned until then. The workgroup's own
  limit is exact; the manual and the dialog's hint point at it.
- **Trino's protocol tested nightly only.** A change that breaks the real protocol passes the
  pull request's small server and fails the next nightly run. The small server's answers are
  copied from the container's, and are updated when the nightly job shows they drifted.
- **Starburst and Presto untried.** Their servers aren't in CI and need accounts or a gigabyte
  more of images; the demo note lists them to try by hand before release.
- **Session state behind a transaction pooler.** A console's `SET`, temporary table or
  `LISTEN` lasts only for its transaction's server connection, and the next statement may get
  another. DbRover sets nothing of its own on the session; the manual's Neon and Supabase
  pages say to use the session port (Supabase's 5432, Neon's host without `-pooler`) for work
  that needs it.
- **BigQuery's answers written from its documentation.** The replayed exchanges show DbRover's
  requests are well formed and that it reads Google's documented answers; an error's exact
  text, `totalBytesProcessed` while a job runs and when `bytesBilledLimitExceeded` comes are
  unknown until the live run, and the emulator differs where it matters most. The live test
  and the demo note's list are how the user finds out.
- **Estimates that aren't exact.** A dry run's bytes are an upper bound on clustered tables, a
  lower bound (or 0) on external tables and under row-level security. `maximumBytesBilled`
  keeps an underestimate from billing more than the limit, except on a statement the user let
  through; the question says when its estimate is a lower bound.
- **A free preview that isn't the query.** **Open data** on a table answers a `SELECT … LIMIT`
  from `tabledata.list`. Only that exact shape on a table is answered so, and the dry run of it
  says 0 bytes, so the console and the bill agree; any edit makes it a query.
- **Snowflake's answers written from its documentation.** The replayed exchanges show DbRover's
  requests are well formed and that it reads Snowflake's documented answers; a timeout's code,
  the text of semi-structured and geospatial values, and how a request's `timeout` meets a
  warehouse's limit are unknown until the live run, and there is no emulator to narrow them.
  The live test and the demo note's list are how the user finds out.
- **A minute billed for a preview.** **Open data** on a suspended warehouse resumes it, billed
  a minute at least. Everything else DbRover runs by itself is a `SHOW`, and the manual says
  which actions resume the warehouse.
- **A context that only looks like a session.** A console's `USE` is kept by DbRover, not by
  Snowflake, so a name that doesn't exist fails on the next statement rather than on the `USE`,
  and `ALTER SESSION` or a transaction doesn't last past its statement. The manual says so, and
  DbRover's message on such a failure explains it.
- **Databricks's answers written from its documentation.** The replayed exchanges show DbRover's
  requests are well formed and that it reads Databricks's documented answers; how values are
  written in `JSON_ARRAY`, the words of its errors, and what an expired link answers are unknown
  until the live run. The live test and the demo note's list are how the user finds out.
- **A time limit that overshoots.** DbRover cancels a Databricks statement at the poll past its
  limit, up to about two seconds late, and Databricks's cancel "might silently fail"; the next
  poll says whether it did, and the warehouse bills until the statement stops. The manual points
  at the warehouse's own `STATEMENT_TIMEOUT` for a limit Databricks keeps.
- **A warehouse started by an explicit action.** **Open data** and Explain report's `EXPLAIN
  COST` start a stopped warehouse, billed its minutes until it stops again (ten at least on pro
  and classic warehouses). Everything else DbRover runs by itself reads REST APIs that start
  nothing, and the manual says which actions start the warehouse.
- **Links that carry the data.** An external link is a bearer address to the result for up to 15
  minutes, and its `http_headers` may hold a decryption key. Neither is logged, written to the
  history or shown in an error; the download never carries the workspace token.
