# Reach a database through an SSH tunnel

The shop's PostgreSQL server accepts connections only from inside its own network. You can sign
in with SSH to a jump host on that network. Connect DbRover to the database through it, with no
`ssh -L` to run first.

**You need:** the sample shop (`just shop`). Its SSH test server, at `localhost` port `55222`,
plays the jump host, and reaches the database as `postgres` on port `5432`, a name your own
machine doesn't know. The cookbook's settings already have the result, **shop-via-ssh**; the
steps make one of your own beside it.

## Steps

1. Click **+** at the top of the explorer and choose **PostgreSQL**.
2. Fill in the database as **the jump host sees it**: **Name** `shop-tunnel`, **Host**
   `postgres`, **Port** `5432`, **Database** `dbrover`, **User** `dbrover`, **Password**
   `dbrover`.
3. Tick **Connect through an SSH server**, and fill in the jump host: **SSH host** `localhost`,
   **SSH port** `55222`, **SSH user** `dbrover`, **SSH login** **Password**, **SSH password**
   `dbrover`.
4. Click **Save**, then expand **shop-tunnel** in the explorer. The first time DbRover meets
   the SSH server, it shows the server's fingerprint and asks **Trust the SSH server
   localhost:55222?** On a real jump host, compare the fingerprint with the one its
   administrator gives you (`ssh-keygen -lf` on the server's host key); here, click **Trust and
   connect**.
5. Right-click **shop-tunnel**, choose **New query console**, and run:

   ```sql
   SELECT inet_client_addr(), count(*) FROM shop.order_lines;
   ```

In `data_sources.toml`, the cookbook's **shop-via-ssh** is:

```toml
{{#include ../../../examples/cookbook/data_sources.toml:shop-via-ssh}}
```

## What you should see

The data source connects, and the explorer lists the database's schemas, `shop` among them.
The query returns `720`, the same order lines as **shop-postgres**, which reaches the same server
directly on `localhost` port `55432`, and the address the database sees the connection come from:
the SSH server's, on the compose network (`172.18.0.5`, say), where a query on **shop-postgres**
shows your own machine's. The explorer and every console of the data source share one tunnel,
which closes with the last of them.

Trusting the server adds its key to `~/.ssh/known_hosts`, the file `ssh` itself keeps. Until
then, **Test connection** in the dialog stops with *the SSH server localhost:55222 is not known
yet*, and the fingerprint; once it is trusted, testing connects.

## Variations

- **A key instead of a password:** choose **SSH login** **Key file** and your private key in
  OpenSSH's format, or **SSH agent** to use the keys your agent holds, as `ssh` does.
- **A database on the jump host itself:** **Host** `localhost`, since that is the database's
  address as the SSH server sees it.
- **A jump host that differs per machine:** write `${BASTION}` as the **SSH host**, and set
  `BASTION` in each machine's environment (see
  [Placeholders](../data-sources.md#placeholders-variable)).
- **Another engine:** every server engine has the same section: MySQL and MariaDB, SQL Server,
  ClickHouse, Redis, MongoDB, Elasticsearch and OpenSearch, Cassandra and ScyllaDB, and Trino.

## See also

- [SSH tunnels](../data-sources.md#ssh-tunnels): every field, the host key check and
  `known_hosts`.
- [Troubleshooting SSH tunnels](../troubleshooting.md#ssh-tunnels)

*Walked through with DbRover 0.41 on 2026-11-28, on the sample shop.*
