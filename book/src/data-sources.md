# Data sources

A *data source* is a saved connection: which database to connect to and how. DbRover keeps the
list in a file (see [Where DbRover keeps its files](files.md)) and passwords in your system's
keychain, never in that file.

If words such as *TLS*, *SSH tunnel* or *keychain* are new to you, see
[Words this manual uses](glossary.md).

## Adding one

Click **+** at the top of the explorer (or **New data source** on the Welcome tab) and choose
**PostgreSQL**, **SQLite**, **MySQL / MariaDB**, **SQL Server**, **DuckDB**, **ClickHouse**,
**Redis / Valkey**, **MongoDB**, **Elasticsearch / OpenSearch**, **Cassandra / ScyllaDB** or
**Trino / Presto**. The engines only a cloud runs are in that cloud's menu below them: **DynamoDB**
and **Amazon Athena** under **Amazon Web Services**, **BigQuery** under **Google Cloud**. They
sign in with your cloud account rather than a password: see [DynamoDB](dynamodb.md),
[Athena and Trino](athena-trino.md) and [BigQuery](bigquery.md). **Snowflake** and
**Databricks**, which run on every cloud, are under **Other cloud services**, signing in with a
key pair, a token, OAuth or a CLI: see [Snowflake](snowflake.md) and
[Databricks](databricks.md).

A data source added this way is in no project. To put it straight into one, use **New data
source ›** on that project's header instead; see [Projects](explorer.md#projects).

![The New PostgreSQL data source dialog](images/data-source-dialog.png)

Every kind has:

- **Name** — how it appears in the explorer. Leave it empty and DbRover names it for you:
  `database@host` for a server, the file name for SQLite.
- **Colour** — optional. The colour tints the data source's row in the explorer, the tabs of its
  consoles and a band along the top of each console. Giving production a red and your local copy
  nothing makes it hard to run something in the wrong place.
- **Safety** — how careful DbRover is with the data. See [Safety levels](#safety-levels).

**PostgreSQL** adds:

| Field | Default | Notes |
| --- | --- | --- |
| Host | `localhost` | Name or IP address of the server. |
| Port | `5432` | A number from 1 to 65535. |
| Database | `postgres` | The database to connect to. The explorer lists the server's other databases too. |
| User | `postgres` | |
| TLS | `prefer` | Whether to encrypt the connection; see below. |
| SSH | off | Connect through an SSH server; see [SSH tunnels](#ssh-tunnels). |
| Sign in with | Password | **Password**, or a cloud account's token: **AWS IAM**, **Google Cloud** or **Microsoft Entra ID**, which [needs TLS](cloud.md#a-token-needs-tls) `require` or `verify-full`; see [Signing in with a cloud account](cloud.md#signing-in-with-a-cloud-account). |
| Password | none | Stored in the keychain when you save. See below. |
| Password from a command | off | Run a program for the password instead, for cloud tokens and secret stores; see [Password from a command](#password-from-a-command). |
| MCP login | none | Another user, only for AI assistants; see [The MCP login](mcp.md#the-mcp-login). |
| MCP password | none | Shown once there is an MCP login. Stored in the keychain apart from the password. |

### TLS

**TLS** encrypts the connection, which hosted databases usually require. The modes are the
ones PostgreSQL's own tools call `sslmode`, so a provider's connection guide reads the same:

| Mode | Encrypts | Checks the server's certificate |
| --- | --- | --- |
| `disable` | Never | — |
| `prefer` | If the server offers it, otherwise connects unencrypted | No |
| `require` | Always; fails if the server can't | No |
| `verify-full` | Always | Yes: signed by an authority you trust, and naming the host you typed |

`prefer` and `require` keep anyone on the network from reading what you send, but not from
pretending to be the server. Use `verify-full` for anything that matters.

With `verify-full`, a **CA file** row appears. Leave it empty for servers whose certificate is
signed by a public authority (the same ones web browsers trust). For a private or self-signed
certificate, give the authority's certificate as a PEM file, typed or picked with **Browse…**:
for example the bundle your cloud provider publishes for its managed databases. The **Host**
must be a name (or IP address) the certificate lists.

DbRover encrypts with [rustls](https://github.com/rustls/rustls), so there is no OpenSSL to
install. Client certificates aren't supported yet.

**MySQL / MariaDB** has the same fields as PostgreSQL, with these defaults:

![The New MySQL / MariaDB data source dialog](images/mysql-data-source-dialog.png)

| Field | Default | Notes |
| --- | --- | --- |
| Host | `localhost` | Name or IP address of the server. |
| Port | `3306` | |
| Database | `mysql` | The database unqualified names refer to, as `USE` would set. The explorer lists every database you may see. |
| User | `root` | |
| TLS | `prefer` | As for PostgreSQL. MySQL 8 and MariaDB 11.4 encrypt by default, with a self-signed certificate unless the server is given one, so `verify-full` needs that server's CA file. |
| Sign in with | Password | As for PostgreSQL. A cloud sign-in needs TLS `require` or `verify-full`. |
| Password | none | Stored in the keychain when you save. |
| MCP login | none | Another user, only for AI assistants; see [The MCP login](mcp.md#the-mcp-login). |
| MCP password | none | Shown once there is an MCP login. Stored in the keychain apart from the password. |

One data source type serves both: DbRover tells MySQL and MariaDB apart once it connects, and
**Test connection** says which it found ("Connected to MariaDB 11.4.4").

**SQL Server** has the same fields too, for SQL Server and Azure SQL, with these defaults. Its MCP
login is required for [MCP clients](mcp.md) to use it at all, since SQL Server has no read-only
mode: see [How the permissions are enforced](mcp.md#how-the-permissions-are-enforced).

![The New SQL Server data source dialog](images/sqlserver-data-source-dialog.png)

| Field | Default | Notes |
| --- | --- | --- |
| Host | `localhost` | Name or IP address of the server. For Azure SQL, the server's name, such as `myserver.database.windows.net`. |
| Port | `1433` | Named instances aren't looked up: give the instance's port. |
| Database | `master` | The database the console works in. The explorer lists every database the login may open. |
| User | `sa` | A SQL Server login. Windows sign-in isn't supported yet; for Microsoft Entra ID, choose it in **Sign in with** (see [Signing in with a cloud account](cloud.md#signing-in-with-a-cloud-account)). |
| TLS | `prefer` | SQL Server always offers encryption, with a certificate of its own making unless it is given one, so `prefer` and `require` encrypt without checking it, and `verify-full` needs that server's CA file (or, for Azure SQL, nothing: its certificate is publicly signed). |
| Sign in with | Password | **Password**, or **Microsoft Entra ID** for Azure SQL. |
| Password | none | Stored in the keychain when you save. |

**Test connection** says which server it reached ("Connected to SQL Server 16.0.4305.5"; 16 is
SQL Server 2022).

**ClickHouse** has the same fields, with these defaults:

![The New ClickHouse data source dialog](images/clickhouse-data-source-dialog.png)

| Field | Default | Notes |
| --- | --- | --- |
| Host | `localhost` | Name or IP address of the server. For ClickHouse Cloud, the service's host name. |
| Port | `8123` | ClickHouse's HTTP port: DbRover speaks HTTP to ClickHouse, not its native protocol on 9000. |
| Database | `default` | The database unqualified names refer to, as `USE` would set. The explorer lists every database you may see. |
| User | `default` | |
| TLS | `disable` | `disable`, `require` or `verify-full`; see below. |
| Password | none | Stored in the keychain when you save. |
| MCP login | none | Another user for AI assistants, optional: they read in ClickHouse's read-only mode either way. See [The MCP login](mcp.md#the-mcp-login). |
| MCP password | none | Shown once there is an MCP login. Stored in the keychain apart from the password. |

ClickHouse serves HTTPS on a port of its own (8443) rather than offering encryption on the HTTP
one, so there is no `prefer`: choosing `require` or `verify-full` moves the port to `8443`, and
`disable` moves it back, unless you typed a port of your own. ClickHouse Cloud only accepts
HTTPS, with a publicly signed certificate, so `verify-full` with no CA file works there.

**Test connection** says which server it reached ("Connected to ClickHouse 25.8.33.6").

**Redis / Valkey** serves Redis, Valkey and Dragonfly, which speak the same protocol. It has the
same fields, with these defaults:

| Field | Default | Notes |
| --- | --- | --- |
| Host | `localhost` | Name or IP address of the server. |
| Port | `6379` | |
| Database number | `0` | The numbered database the console uses, as `SELECT` would choose. The explorer lists every database that holds keys. |
| User | `default` | An ACL user, or `default`, the user every server starts with. Left empty, DbRover signs in as `default`. |
| TLS | `disable` | `disable`, `require` or `verify-full`, as for ClickHouse: Redis serves TLS on a port of its own, set in its configuration, with no usual number, so the port stays as it is. |
| Password | none | The ACL user's password, or the server's `requirepass`. Stored in the keychain when you save. |
| MCP login | none | Required for AI assistants, since Redis has no read-only mode: an ACL user that may only read; see [The MCP login](mcp.md#the-mcp-login). |
| MCP password | none | Shown once there is an MCP login. Stored in the keychain apart from the password. |
| Key separator | `:` | What the explorer groups keys by: `user:42:cart` sits under `user` › `42`. Empty lists keys ungrouped. See [the explorer](explorer.md). |

**Test connection** says which server it reached and its version ("Connected to Valkey 9.1.3").
DbRover connects to one server; Redis Cluster and Sentinel aren't supported yet.

**MongoDB** connects to a server with the same fields, or to a server or cluster through a
connection string. Choose which under **Connect with**:

| Field | Default | Notes |
| --- | --- | --- |
| Host | `localhost` | With **Server**: the name or IP address of one server. DbRover talks to that server alone, even if it belongs to a replica set; use a connection string to reach the whole set. |
| Port | `27017` | |
| Connection string | none | With **Connection string**: `mongodb://…` or `mongodb+srv://…`, as MongoDB Atlas hands it out. Its options, such as `replicaSet`, `tls` or `authMechanism`, apply as written. Paste it whole: its user and password move to their own fields, and the password to the keychain, so the string is kept without them. |
| Database | `test` | The database the console's commands run in until `use` changes it, as the shell starts in `test`. The explorer lists every database the user may see. |
| User | none | Leave it empty for a server without access control. |
| Password | none | Stored in the keychain when you save. |
| Auth database | `admin` | Where the user is defined, the shell's `--authenticationDatabase`. |
| TLS | `disable` | With **Server**: `disable`, `require` or `verify-full`. MongoDB serves TLS or not on a port, so there is no `prefer`. Through an SSH tunnel, `verify-full` isn't offered: the driver would check the certificate against the tunnel's end rather than the server's name. A connection string sets TLS itself (`tls=true`, or `mongodb+srv://`, which turns it on). |
| MCP login | none | Required for AI assistants, since MongoDB has no read-only mode: a user with only the `read` role; see [The MCP login](mcp.md#the-mcp-login). |
| MCP password | none | Shown once there is an MCP login. Stored in the keychain apart from the password. |

**Test connection** says which server it reached and its version ("Connected to MongoDB 8.2.1").
Passwords (SCRAM) work today; X.509 certificates and AWS sign-in are planned.

**Elasticsearch / OpenSearch** connects to one node of a cluster, Elasticsearch's or
OpenSearch's, over its REST API. It has no database: a cluster's indices belong to none. Choose
what it signs in with under **Sign in with**:

| Field | Default | Notes |
| --- | --- | --- |
| Host | `localhost` | The name or IP address of one node. For an Elastic Cloud deployment, its Elasticsearch endpoint's host name, such as `my-deployment.es.us-east-1.aws.elastic.cloud`. |
| Port | `9200` | `443` for Elastic Cloud. |
| User | `elastic` | With **User and password**. Leave it empty for a node without security. |
| Password | none | With **User and password**. Stored in the keychain when you save. |
| API key | none | With **API key**: the encoded key Elasticsearch gives (`POST /_security/api_key` answers it as `encoded`, and Kibana shows it when you create one). Stored in the keychain, in the password's place; it says who it signs in as, so there is no user. |
| TLS | `disable` | `disable`, `require` or `verify-full`. A node serves HTTPS or HTTP on its port, not both, so there is no `prefer`. Elastic Cloud needs `verify-full`, with no CA file. A node whose security was set up when it was installed serves HTTPS with its own authority: point **CA file** at its `http_ca.crt`. |
| MCP login | none | Required for AI assistants, since neither server has a read-only mode: a user or API key with only the `monitor` cluster privilege, and `read`, `view_index_metadata` and `monitor` on its indices. |
| MCP password | none | Shown once there is an MCP login. Stored in the keychain apart from the password. |

**Test connection** says which server it reached and its version ("Connected to
Elasticsearch 9.5.5", or "Connected to OpenSearch 3.9.0"). Amazon OpenSearch Service's AWS
sign-in is planned.

**Cassandra / ScyllaDB** connects to a node of an Apache Cassandra or ScyllaDB cluster over
CQL's native protocol:

![The New Cassandra / ScyllaDB data source dialog](images/cassandra-data-source-dialog.png)

| Field | Default | Notes |
| --- | --- | --- |
| Host | `localhost` | The name or IP address of one node. DbRover reaches the cluster's other nodes at the addresses it gives them, and through this node when one of those doesn't answer within a second, as a node in Docker or behind NAT gives one only its own network reaches. |
| Port | `9042` | `9142` once TLS is chosen, the port most servers take CQL over TLS on. |
| Keyspace | none | The keyspace a console starts in, as `USE` would choose; unqualified names resolve in it. Left empty, only qualified names (`shop.orders`) resolve until a `USE`. The explorer lists every keyspace either way. |
| User | `cassandra` | A role that may log in. Leave it empty for a cluster that doesn't ask for a password. |
| Password | none | Stored in the keychain when you save. |
| TLS | `disable` | `disable`, `require` or `verify-full`. CQL over TLS is a port of its own on most servers, so there is no `prefer`. `verify-full` checks the certificate against the host you typed. |
| Local datacenter | none | The datacenter requests go to first, as the cluster names it (`datacenter1`, `us-east`). A cluster in one datacenter doesn't need it. |
| Statement timeout | the server's | In seconds: how long DbRover waits for a statement. On ScyllaDB, each `SELECT` also runs `USING TIMEOUT` it, so the server stops a query that runs longer, too. Left empty, the server's own timeouts apply (5 seconds for most reads). |
| MCP login | none | Required for AI assistants, since neither server has a read-only mode: a role with only the `SELECT` permission. |
| MCP password | none | Shown once there is an MCP login. Stored in the keychain apart from the password. |

**Test connection** says which server it reached and its version ("Connected to ScyllaDB
2026.3.4", or "Connected to Apache Cassandra 5.0.9"). Passwords work today; certificates as
the login are planned.

**SQLite** adds:

![The New SQLite data source dialog](images/sqlite-data-source-dialog.png)

- **File** — the full path to the database file. Type or paste it, or use the buttons under the
  field:
  - **Browse…** opens your system's file dialog to pick an existing database. It shows every
    file, because SQLite databases end in `.db`, `.sqlite`, `.sqlite3` or nothing at all.
  - **New…** opens your system's Save dialog and creates an empty database file where you
    choose, then fills in the path and clears **Read-only**. The message under the form says
    whether it worked; click **Save** to keep the data source. DbRover never overwrites an
    existing file, even if the Save dialog asked whether to replace it and you said yes: pick
    another name instead.

  Connecting never creates a file, so a typo in the path is an error rather than a new, empty
  database. **New…** is the only way DbRover creates one.
- **Read-only** — opens the file read-only. Statements that would change it fail with SQLite's
  error.

**DuckDB** has three kinds of database, chosen under **Database**:

![The New DuckDB data source dialog](images/duckdb-data-source-dialog.png)

- **File** — a DuckDB database file (`.duckdb`), with **File**, **Browse…**, **New…** and
  **Read-only** as for SQLite. Only one program at a time may have a DuckDB file open for
  writing, and no other may have it open at all meanwhile, so connecting fails while another
  program (the `duckdb` command, say) has it open for writing. Within DbRover, a file is open
  one way at a time too: a data source that opens it read-only (its **Read-only** box, or the
  read-only safety level) can't connect while another has it open for writing, or the other
  way round, and the error says which to disconnect.
- **In memory** — an empty database that lives as long as the connection, for querying files
  rather than storing data: DuckDB reads CSV, Parquet and JSON files directly. Each console has
  its own, and everything created in it is gone when it disconnects.
- **MotherDuck** — a database on MotherDuck, hosted DuckDB, signed in to with a token; see
  [Object storage and MotherDuck](object-storage.md#motherduck).

Any of them can **Read from a bucket** in Amazon S3, Google Cloud Storage or Azure Blob
Storage, which the explorer then lists beside the database: see
[Object storage and MotherDuck](object-storage.md).

DuckDB is part of DbRover, so there is nothing to install. **Test connection** says which
version it is ("Connected to DuckDB 1.5.6").

### SSH tunnels

Many databases only accept connections from inside their own network, through a *jump host*
(or *bastion*) you reach with SSH. Tick **Connect through an SSH server** and DbRover opens an
SSH tunnel for you before connecting: no `ssh -L` to run first, and nothing to install. Every
server engine has it: PostgreSQL, MySQL and MariaDB, SQL Server, ClickHouse, Redis,
Elasticsearch and OpenSearch, Cassandra and ScyllaDB, Trino, and MongoDB with the **Server**
form (a connection string may name several servers, or none). Through a tunnel, a Cassandra or ScyllaDB
data source reaches every node of the cluster through the node it names.

The cookbook has a worked example: [Reach a database through an SSH tunnel](cookbook/ssh-tunnel.md).

![A PostgreSQL data source behind a bastion, signing in with a key file](images/ssh-data-source-dialog.png)

| Field | Default | Notes |
| --- | --- | --- |
| SSH host | none | The SSH server's name or IP address. |
| SSH port | `22` | |
| SSH user | none | Whom to sign in to the SSH server as. |
| SSH login | SSH agent | How to sign in; see below. |
| Key file | none | For **Key file**: your private key, in OpenSSH's format. **Browse…** opens `~/.ssh`. |
| Passphrase | none | For an encrypted key. Stored in the keychain when you save. |
| SSH password | none | For **Password**. Stored in the keychain when you save. |

**Host**, **Port** and **Database** above stay the database's own, as the SSH server sees it:
often a private address such as `10.0.4.12`, or `localhost` when the database runs on the SSH
server itself. TLS still checks the database's certificate against that host, so `verify-full`
works through a tunnel too.

The ways to sign in:

- **SSH agent** uses the keys your running agent holds, as `ssh` does: the agent `SSH_AUTH_SOCK`
  names on macOS and Linux, and Windows' OpenSSH agent or Pageant on Windows. Nothing is stored.
- **Key file** signs in with a private key. An encrypted key's passphrase is asked for the first
  time it is needed, like a password, and kept in the keychain; an unencrypted key never touches
  the keychain.
- **Password** signs in with the SSH user's password, kept in the keychain.

The SSH settings take [placeholders](#placeholders-variable) like the server's, and they travel
in an [export](sharing.md); the passphrase and password stay in each machine's keychain.

**The SSH server's host key** is checked against `~/.ssh/known_hosts`, the file `ssh` itself
keeps, so a server you already reach with `ssh` is trusted by DbRover too. The first time DbRover
meets one it doesn't know, it shows the key's SHA-256 fingerprint and asks. Compare it with the
fingerprint the server's administrator gives you (`ssh-keygen -lf` on the server's host key):
**Trust and connect** adds it to `known_hosts` and connects. A server whose key has changed
since is refused, with the line of `known_hosts` to remove if the change was expected; see
[Troubleshooting](troubleshooting.md#ssh-tunnels).

![Connecting to an SSH server for the first time shows its fingerprint](images/host-key-prompt.png)

A data source's consoles and its explorer share one tunnel, which closes with the last of them.

## Testing the connection

**Test connection** connects with what is in the form right now, checks the connection works,
and disconnects. The result appears under the form ("Connected to PostgreSQL 17.6", or the
error) and in the log console. Nothing is saved by testing, not even the password.

## Saving

**Save** checks the form and saves the data source. Required fields left empty, or a port that
isn't a number, show a message under the form instead. The dialog stays open until the save has
gone through; if it fails, the reason is shown in the dialog.

**Cancel**, **Esc** or a click outside the dialog closes it without saving.

## An example: the shop on PostgreSQL

With the sample shop loaded (`just shop`; see [The sample shop](cookbook/shop.md)), a
PostgreSQL server runs on your machine, and this adds a data source for it from scratch:

1. Click **+** at the top of the explorer and choose **PostgreSQL**. The **New PostgreSQL data
   source** dialog opens.
2. Fill in **Name** `my-shop`, **Host** `localhost`, **Port** `55432`, **Database** `dbrover`,
   **User** `dbrover` and **Password** `dbrover`. Leave **TLS** at `prefer`: the server in a
   local container has no certificate, and `prefer` connects without one.
3. Click **Test connection**. The line under the form says *Connected to PostgreSQL 17*, with
   the exact version after it.
4. Click **Save**. **my-shop** appears in the explorer, under **No project** if you have
   projects.
5. Expand **my-shop**: DbRover connects, then lists the server's database **dbrover**. Under
   **dbrover › shop › tables** are `customers`, `order_lines`, `products` and `visits`.
   Right-click `products` and choose **Open data**: eight rows, from the *City bike* to the
   *Bell*.

For your own server, the same five fields are usually all you need: its host, port, database,
user and password, from whoever runs it or from your provider's connection details. If
**Test connection** fails, the message under the form says why; see
[Troubleshooting](troubleshooting.md) for the usual ones.

A SQLite file is quicker still: choose **SQLite**, click **Browse…** and pick the file, such as
the shop's `target/cookbook/shop.db`. [Your first query](first-query.md) makes one from
nothing.

## Safety levels

A colour only marks a data source. Its **safety level** decides what its consoles may change:

| Level | What happens |
| --- | --- |
| **Normal** | Changes run when asked. Only an `UPDATE` or `DELETE` without `WHERE` asks first (see [Query consoles](consoles.md#statements-that-change-every-row)). |
| **Careful** | Every change asks first, naming the data source: statements that change data or the schema, and edits in the grid. New consoles start in **Manual commit** mode. |
| **Read-only** | Changes are refused. DbRover reads each statement before sending it and refuses anything but reading, then runs it in the database's own read-only mode, which also stops a write hidden in a function. The grid can't be edited. |

![Red suggests Careful in the data source dialog](images/safety-level.png)

Picking red for a data source whose level is Normal suggests **Careful**, since red usually marks
production; **Make it careful** takes the suggestion. The level is its own setting, so a red data
source can stay Normal, and a careful one can be any colour.

The cookbook has a worked example: [Make production hard to change by accident](cookbook/careful-production.md).

The level holds for AI assistants as far as it can (see
[Safety levels and assistants](mcp.md#safety-levels-and-assistants)). **Read-only** refuses
an assistant every change, whatever its project allows. **Careful** can't ask, since nobody is
there to answer during an assistant's call, so the project's permissions decide, as for
**Normal**.

A stricter level that a `git pull`, a synced folder, an import or an edit by hand gives a data
source applies at once. A looser one doesn't: DbRover keeps the level you left it at, on each
computer, and says so under **Safety** in the data source's dialog. Choose the level you want
there and save.

Read-only uses the same checks as an AI assistant's read-only projects (see
[Connecting an AI assistant](mcp.md)):

- **PostgreSQL** runs each statement in `BEGIN READ ONLY`, **MySQL and MariaDB** in
  `START TRANSACTION READ ONLY`, rolled back once its rows are read. **SQLite** and **DuckDB**
  open the file read-only, so `SELECT nextval('orders_id')` fails on DuckDB, since it advances
  the sequence. **ClickHouse** sends `readonly = 2` with every statement: ClickHouse then
  refuses changes, and lifting the setting, while a query's own `SETTINGS` still run.
- **SQL Server**, **Redis**, **MongoDB**, **Elasticsearch**, **OpenSearch**, **Cassandra**,
  **ScyllaDB**, **DynamoDB**, **Athena**, **Trino**, **BigQuery**, **Snowflake** and
  **Databricks** have no read-only mode for one connection: statements are still checked, but a write inside a
  procedure, a function or a script isn't stopped. The dialog says so. Sign in as a user who
  may only read to have the database refuse it; [The MCP login](mcp.md#the-mcp-login) shows how
  to make one on each.
- A **DuckDB** database **in memory** can't be opened read-only: statements are checked, and
  what it holds is gone when it disconnects anyway. A **MotherDuck** database isn't opened
  read-only either. The dialog says so.
- A read-only mode guards the database it opened. A DuckDB console can still reach other files,
  with `COPY … TO` or `ATTACH`, which the check refuses as administration.
- Anything that isn't a plain read is refused, including `SET`, `BEGIN` and statements DbRover
  can't parse, since what they do can't be told. So is a statement the database could read
  differently, such as one with a `/*! … */` comment, which MySQL and MariaDB run; the message
  says what to leave out.

## Placeholders: `${VARIABLE}`

Host, port, database, user, a SQLite or DuckDB file, a CA file and a bucket's fields may hold
`${NAME}` placeholders, which DbRover replaces with the environment variable `NAME` each time it
connects.
One shared list of data sources then works on machines whose settings differ: each machine sets
`PGHOST`, say, and the data source's host is `${PGHOST}`. A placeholder can be part of a value
(`db-${ENV}.internal`), and a path starting with `~` is in your home folder.

![Placeholders in the host, port and user, with what each resolves to](images/data-source-placeholders.png)

Under each field with a placeholder, the dialog shows what it resolves to now, or which variable
isn't set. Connecting with an unset variable stops with an error that names the setting:
*could not resolve the host: ${PGHOST} is not set*.

Variables come from the environment DbRover was started in. On macOS, an app opened from the
Finder or the Dock doesn't see what your shell profile sets; start it from a terminal
(`open -a dbrover`, after exporting the variables), or set them with `launchctl setenv`.

## Passwords and the keychain

Passwords, API keys and tokens, for every engine that has one, are stored in your operating
system's credential store: the Keychain on
macOS, Credential Manager on Windows, the Secret Service (GNOME Keyring, KWallet) on Linux.
Each entry has the service name `dbrover` and, as its account, the data source's ID, a long
string that never changes even if you rename the data source.

- **When you save**, a typed password is written to the keychain. When you edit a data source
  the password field is empty and says *unchanged*: leave it empty to keep the saved password,
  or type a new one to replace it.
- **When DbRover connects** — the explorer, each console, and Test connection with an empty
  password field — it reads the password from the keychain. On macOS the system may ask whether
  to let DbRover use it; see [Troubleshooting](troubleshooting.md#the-keychain-keeps-asking).
- **When there is none**, or the keychain can't be read (locked, declined, or missing on this
  system), connecting asks for the password. **Save to keychain** is ticked, so you are asked
  once. Whatever you type is also kept in memory until DbRover quits, so the data source still
  connects if the keychain refuses it or you untick the box. A server that needs no password
  (local *trust* login, say) works with the field left empty.
- **When you delete** a data source, its keychain entry is removed too.
- **An MCP login's password** has an entry of its own, with the data source's ID followed by
  `/mcp` as its account. Only `dbrover mcp` reads it.
- **An SSH password or key passphrase** has one too, with `/ssh` after the ID. It is asked for,
  and saved, the same way as the database password.

![Connecting asks for the password a data source has none saved for](images/password-prompt.png)

SQLite data sources have no password, so DbRover never asks the keychain for them.

## Password from a command

Some passwords aren't for keeping: an AWS RDS or Google Cloud SQL login token lasts fifteen
minutes or an hour, and a password in 1Password or Vault belongs there, not in a second store.
For RDS, Cloud SQL and Azure, [Sign in with](cloud.md#signing-in-with-a-cloud-account) a cloud
account does this without a command; a command covers everything else.
Tick **Password from a command** and DbRover runs a program on every connection, and its output
is the password. Every server engine has it: PostgreSQL, MySQL and MariaDB, SQL Server,
ClickHouse, Redis, MongoDB, Elasticsearch and OpenSearch (for the password or the API key),
Cassandra and ScyllaDB, and Trino.

The cookbook has a worked example: [Keep a password in your password manager](cookbook/password-command.md).

**Password command** takes the program, then each argument, **one per line**. There is no shell,
so nothing is quoted: a line is one argument, spaces and all, and `|`, `>` or `$(…)` mean nothing
special. `{host}`, `{port}`, `{user}` and `{database}` are filled in from the data source, after
its [placeholders](#placeholders-variable) are resolved. Some commands that work:

| For | Command, one line each |
| --- | --- |
| AWS RDS and Aurora (IAM) | `aws` `rds` `generate-db-auth-token` `--hostname` `{host}` `--port` `{port}` `--username` `{user}` `--region` `eu-west-1` |
| Google Cloud SQL (IAM) | `gcloud` `sql` `generate-login-token` |
| Azure Database (Entra ID) | `az` `account` `get-access-token` `--resource-type` `oss-rdbms` `--query` `accessToken` `--output` `tsv` |
| 1Password | `op` `read` `op://Work/{host}/password` |
| HashiCorp Vault | `vault` `kv` `get` `-field=password` `secret/db/{user}` |

What the program writes to standard output, without the spaces and line break around it, is the
password. It is never saved: not in the keychain, the log, the history or any file. Each
connection runs the program again (the explorer, each console, reconnecting after a dropped
connection), so a token that has expired is never reused. Through an [SSH tunnel](#ssh-tunnels)
it runs once the tunnel is open, and `{host}` is still the database's own host.

**The first time** a data source's command runs, DbRover shows it in full, as the list it runs,
and asks **Run this command for a password?** **Run and connect** remembers it and connects;
from then on it runs without asking. Change the command, even one argument, and it asks again.
What you trusted is kept in `trusted_commands.toml` with the commands of
[actions](customising.md#the-first-run), on this machine only: a data source you
[import](sharing.md) brings its command, and asks before it first runs here. **Test connection**
runs the command in the form without asking, since you are looking at it, and remembers nothing.

![Connecting the first time shows the password command and asks](images/password-command-prompt.png)

A command that fails stops the connection with how it ended and what it wrote to standard
error: *could not get the password: aws failed (exit status: 255): Unable to locate
credentials*. It may take up to a minute, enough for `op` or a browser sign-in to wait for you;
then it is stopped. One that prints nothing, or more than 4 MB, is an error too.

On a Mac, an app opened from the Finder doesn't see your shell's `PATH`, so `aws`, `gcloud` or
`op` installed with Homebrew are "not found". Write the program's full path on the first line:
`which aws` in a terminal prints it, such as `/opt/homebrew/bin/aws`.

[`dbrover mcp`](mcp.md) runs a data source's password command too, but only once you have
trusted it in DbRover: it has nobody to ask. A data source's [MCP login](mcp.md#the-mcp-login)
signs in with its own saved password, never the command's.

## When settings change outside DbRover

A `git pull`, a synced folder or an import can change where a data source connects, and the
password you saved for it would go there too. So DbRover remembers, on each computer, the
settings you last accepted for every data source, and asks before it connects with others:

![Connecting to a data source whose host and user changed shows both, before and now](images/settings-prompt.png)

**Connect** accepts the new settings and connects; **Cancel** connects to nothing and sends
nothing, and the next connection asks again. These are the settings it compares: the engine, the
host and port (or a cloud service's address), the user, the TLS mode, the SSH server, how it
signs in, where Athena writes its results, and the names of any
[environment variables](#placeholders-variable) it didn't use before. A new name, colour,
database or schema doesn't ask.

- **Saving in the data source dialog** accepts what you save, so your own edits never ask.
- **A new data source**, from an import or a pull, connects without asking, unless something
  would be sent that you haven't seen it ask for: a password the keychain already has for it, the
  value of an environment variable, or your [cloud account's token](cloud.md#where-a-token-goes)
  to a server that isn't the provider's own. Typing its password when DbRover asks for it, or
  choosing **Run and connect** for its [password command](#password-from-a-command), accepts
  where it connects.
- **[`dbrover mcp`](mcp.md), [`dbrover report run`](reports.md#from-the-command-line),
  [`dbrover dump run`](dump-restore.md) and scheduled dumps** have nobody to ask, so they stop
  and say so: *the data source's settings changed since you last accepted them*. Connect to the
  data source once in DbRover, and they go on.

What you accepted is in `accepted_settings.toml`, in the [data folder](files.md) rather than
beside `data_sources.toml`, so a copied or shared settings folder never brings it along. The
first start of a DbRover that has this file accepts the data sources you have, as they are.

## Editing, connecting and deleting

Right-click a data source in the explorer for:

| Menu item | What it does |
| --- | --- |
| **Connect** / **Disconnect** | Opens or closes the explorer's connection. Expanding a data source also connects it. |
| **Refresh** | Reloads everything under the data source (while connected). |
| **New query console** | Opens a console on this data source. See [Query consoles](consoles.md). |
| **Open saved console** | Reopens a console you closed, by its file name. Shown when there are any. |
| **Diagrams** | Reopens one of the data source's saved ER diagrams; see [ER diagrams](diagrams.md#diagrams-are-saved). Shown when there are any. |
| **New › Schema…** | Creates a database, on MySQL, MariaDB and ClickHouse, whose schemas are databases. See [Views and schemas](views-schemas.md#new-schema). |
| **New › User…**, **New › Role…** | Creates a role that can log in, or one that can't, on PostgreSQL; an account or a role on MySQL and MariaDB. See [Users and roles](users-roles.md). |
| **New › Login…** | Creates a login on SQL Server, with its server roles and a user in each database you tick. See [Users and roles](users-roles.md#sql-server). |
| **Server activity** | Opens a tab of the server's sessions, who waits on whose locks, and Cancel query and Kill, on PostgreSQL, MySQL, MariaDB, SQL Server and ClickHouse. See [Server activity](server-activity.md). |
| **Search data…** | Opens a tab that finds the rows holding a value across the data source's tables. Also on a database, a schema, a folder of tables and a table. See [Searching data](data-search.md). |
| **Dump…**, **Restore…**, **Saved dumps…** | Dumps the data source, or restores a dump into it, with the engine's own programs, and runs saved dumps on a schedule; PostgreSQL, MySQL, MariaDB, SQLite and DuckDB, once connected. **Dump…** is also on a database, a schema and a table, and **Restore into this database…** on a database. See [Dump and restore](dump-restore.md). |
| **Edit…** | Opens the dialog with the saved settings. |
| **DDL rules…** | The columns Generate DDL and Copy DDL leave out on this data source, where the object helpers are offered. See [DDL rules](objects.md#ddl-rules). |
| **Move to project ›** | Puts the data source in a project, in **No project**, or in a new project. Dragging its row onto a project header does the same. See [Projects](explorer.md#projects). |
| **Delete…** | Asks for confirmation, then removes the data source and deletes its saved password. |
| Your actions | [Custom actions](customising.md#actions) that apply to data sources, at the end of the menu. |

Hover over a data source to see its driver, where it connects to and its connection state. The
dot after its name shows the state of the explorer's connection: amber while connecting, green
when connected, red when the last attempt failed, and no dot when disconnected. A failed
connection's error is in the tooltip and in the log console.
