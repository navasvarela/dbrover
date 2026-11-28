# Snowflake and Databricks without a surprise bill

*Not tried against Snowflake or Databricks yet: neither has a local stand-in, and no step of
this recipe has run on either. The steps follow the reference chapters, which were built against
each service's documented API. See [What to check first](#what-to-check-first).*

Snowflake and Databricks bill the time a warehouse runs, so a query that runs for an hour bills
an hour, whatever it returns. Give the shop's analysts a data source on a small warehouse, with a
role that may only read, and statements stopped after ten minutes.

**You need:** a Snowflake account, or a Databricks workspace with a SQL warehouse, and an
administrator who can make a small warehouse and a read-only role.

## Steps on Snowflake

1. Ask for an X-Small warehouse, `REPORTS_XS`, that suspends itself after a minute, and a role,
   `SHOP_READER`, with `USAGE` on it and `SELECT` on the shop's tables only.
2. Make a key pair, and set its public half on your user, as
   [Snowflake](../snowflake.md#signing-in) shows.
3. Click **+** and choose **Other cloud services › Snowflake**. Fill in **Account**, **User**,
   **Sign in with** **Key pair** and the **Private key file**, and **Warehouse** `REPORTS_XS`,
   **Role** `SHOP_READER` and **Database** `SHOP`, in capitals as Snowflake shows them.
4. **Stop statements after** starts at `10` minutes. Set **Safety** to **Read-only**, click
   **Test connection**, then **Save**.

```toml
{{#include ../../../examples/cookbook/cloud.toml:snowflake}}
```

## Steps on Databricks

1. Ask for a small SQL warehouse that stops itself when idle, and a group that may only read the
   `shop` catalog.
2. Sign in with the Databricks CLI: `databricks auth login --host <workspace>`.
3. Click **+** and choose **Other cloud services › Databricks**. Fill in **Host** as the
   workspace's browser tab shows it, **Sign in with** **Databricks CLI**, the **SQL warehouse**'s
   ID and **Catalog** `shop`.
4. **Stop statements after** starts at `10` minutes. Set **Safety** to **Read-only**, click
   **Test connection**, then **Save**.

```toml
{{#include ../../../examples/cookbook/cloud.toml:databricks}}
```

## What you should see

**Test connection** names the warehouse, its size and whether it is running, without starting
it: *warehouse REPORTS_XS (X-Small, suspended)* on Snowflake. Nothing says beforehand how long a
statement will run, so DbRover asks nothing before one runs; a statement still running after
ten minutes is stopped, by Snowflake, or by DbRover cancelling it on Databricks, and says which
limit stopped it. The warehouse bills until then. Browsing the explorer runs nothing on the
warehouse: only **Open data** does.

## Variations

- **A shorter limit for exploring:** two or three minutes, and a separate data source with a
  longer one for reports.
- **OAuth or an access token:** Snowflake's **OAuth** or **Access token**, and Databricks's
  **Service principal**, **Access token** or, on Azure, **Azure CLI**.
- **For AI assistants:** an **MCP role** on Snowflake, or an **MCP client ID** on Databricks,
  that may only read.

## What to check first

- **Test connection**'s line about the warehouse, on a suspended and on a running one;
- a statement stopped at the limit, and the message saying so;
- a read-only role refused an `UPDATE` by the service;
- each sign-in: Snowflake's key pair, Databricks's CLI.

## See also

- [Snowflake](../snowflake.md) and [Databricks](../databricks.md): every field, the console,
  reports, and what wasn't tried.
- [Cost guards](../cloud.md#cost-guards)
