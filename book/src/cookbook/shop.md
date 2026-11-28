# The sample shop

The recipes run on a made-up bike shop: eight products, twelve customers, and 720 order lines
from 1 September to 30 November 2026, every value from a formula, so the shop is the same on
every machine. None of it is anyone's real data. It is the shop the
[example reports](../reports.md#the-examples) read, put wherever a recipe needs it.

## Where it is

| Data source | Engine | What it holds | Made by |
| --- | --- | --- | --- |
| **shop** | SQLite | `products`, `order_lines` | [`shop.sql`](https://github.com/navasvarela/dbrover/blob/main/examples/reports/shop.sql) |
| **shop-postgres** | PostgreSQL | The schema `shop`: `products`, `customers` and `order_lines`, the same rows, and `visits`, 200,000 page views | [`shop-postgres.sql`](https://github.com/navasvarela/dbrover/blob/main/examples/cookbook/shop-postgres.sql) |
| **shop-via-ssh** | PostgreSQL, through an SSH tunnel | The same database as **shop-postgres** | — |
| **crm** | MongoDB | `customers`, each with a name and an address | [`shop-customers.js`](https://github.com/navasvarela/dbrover/blob/main/examples/reports/shop-customers.js) |
| **lake** | DuckDB, reading the bucket `dbrover` | `shop/archive/`: the order lines of January to August 2026 as Parquet files, one folder per month (`month=2026-01`) | [`archive.sql`](https://github.com/navasvarela/dbrover/blob/main/examples/cookbook/archive.sql), in DuckDB |

The data sources are in
[`examples/cookbook/data_sources.toml`](https://github.com/navasvarela/dbrover/blob/main/examples/cookbook/data_sources.toml),
which `just shop` copies into its settings folder.

## The tables

`products` has an `id`, a `sku` (`B-100`), a `name` (*City bike*), a `category` (`accessories`,
`bikes`, `clothing` or `parts`) and a `price`. The bell is never ordered.

`order_lines` has an `id`, an `order_no` (two lines to an order), a `product_id`, the date it was
`ordered_on`, a `customer_id` (`cust-01` to `cust-12`), a `quantity` and an `amount`. A return is
a line of its own, with a negative quantity and amount: every tenth line returns what the line
before it sold, 72 in all.

`customers`, on PostgreSQL, has each customer's `id`, `name`, `city` and `country`; two have no
country. In MongoDB, the same customers are documents with an `address` holding the city and
country.

`visits`, on PostgreSQL only, has a page view's `id`, when it was `visited_at`, the `customer_id`
of a customer who was signed in (empty for a third of them) and the `path` of the product page.
It has no index but its key, so finding one customer's views reads the whole table, which
[Make a slow query fast from its plan](slow-query.md) is about.

## Numbers to check against

| Month | Order lines | Net sales |
| --- | ---: | ---: |
| September 2026 | 238 | 66,617.16 |
| October 2026 | 245 | 68,435.76 |
| November 2026 | 237 | 65,308.59 |

Over the three months, the customers who bought most are Hazel Hotels (18,094.75), Cedar Cycles
(17,418.88) and Alder Bakery (17,154.86). The archive in the bucket holds 1,944 more order lines,
January to August.

## Making it without the repository

Each script runs in the console of its data source: open it with **File → Open…** and run it
all (see [Files, parameters and find](../files-parameters.md)).

- **shop:** add a SQLite data source with a new file, and run `shop.sql`.
- **shop-postgres:** on a PostgreSQL database you can create a schema in, run
  `shop-postgres.sql`. It replaces the schema `shop`.
- **crm:** on a MongoDB database you can write to, run `shop-customers.js`. It replaces the
  collection `customers`.
- **lake:** copy the repository's
  [`docker/minio/dbrover/shop/archive`](https://github.com/navasvarela/dbrover/tree/main/docker/minio/dbrover/shop/archive)
  folder into a bucket of your own (see [Object storage and MotherDuck](../object-storage.md)),
  or read it where it is, from a DuckDB console, with
  `read_parquet('archive/*/*.parquet', hive_partitioning = true)`.
