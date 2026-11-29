-- Views with the names and columns of the Redshift system views the driver reads (C1d, C7),
-- made from information_schema in a schema of their own, and a schema to find in them. They
-- stand in for Redshift's catalog, not for its data: only the queries and the tree they make
-- are tried with them. What Redshift keeps that PostgreSQL doesn't (encodings, distribution
-- and sort keys, SVV_TABLE_INFO's rows) is written into tables of the stand-in's own.
DROP SCHEMA IF EXISTS dbrover_redshift_stand_in CASCADE;
DROP SCHEMA IF EXISTS dbrover_redshift_sales CASCADE;
CREATE SCHEMA dbrover_redshift_stand_in;
CREATE VIEW dbrover_redshift_stand_in.svv_redshift_databases AS
    SELECT datname::text AS database_name, 'local'::text AS database_type
    FROM pg_database WHERE datallowconn AND NOT datistemplate;
CREATE VIEW dbrover_redshift_stand_in.svv_all_schemas AS
    SELECT catalog_name::text AS database_name, schema_name::text AS schema_name
    FROM information_schema.schemata;
CREATE VIEW dbrover_redshift_stand_in.svv_all_tables AS
    SELECT table_catalog::text AS database_name, table_schema::text AS schema_name,
        table_name::text AS table_name,
        CASE table_type WHEN 'BASE TABLE' THEN 'TABLE'
            WHEN 'FOREIGN' THEN 'EXTERNAL TABLE' ELSE table_type END::text AS table_type
    FROM information_schema.tables;
CREATE VIEW dbrover_redshift_stand_in.svv_all_columns AS
    SELECT table_catalog::text AS database_name, table_schema::text AS schema_name,
        table_name::text AS table_name, column_name::text AS column_name,
        ordinal_position::integer AS ordinal_position, data_type::text AS data_type,
        is_nullable::text AS is_nullable
    FROM information_schema.columns;
CREATE TABLE dbrover_redshift_stand_in.stand_in_keys (
    schema_name text, table_name text, column_name text,
    encoding text, distkey boolean, sortkey integer
);
CREATE VIEW dbrover_redshift_stand_in.svv_redshift_columns AS
    SELECT c.table_catalog::text AS database_name, c.table_schema::text AS schema_name,
        c.table_name::text AS table_name, c.column_name::text AS column_name,
        c.ordinal_position::integer AS ordinal_position, c.data_type::text AS data_type,
        c.column_default::text AS column_default, c.is_nullable::text AS is_nullable,
        COALESCE(k.encoding, 'none') AS encoding, COALESCE(k.distkey, false) AS distkey,
        COALESCE(k.sortkey, 0) AS sortkey,
        col_description(format('%I.%I', c.table_schema, c.table_name)::regclass,
            c.ordinal_position::integer) AS remarks
    FROM information_schema.columns c
    LEFT JOIN dbrover_redshift_stand_in.stand_in_keys k
        ON k.schema_name = c.table_schema AND k.table_name = c.table_name
        AND k.column_name = c.column_name
    WHERE c.table_schema NOT IN ('pg_catalog', 'information_schema');
CREATE TABLE dbrover_redshift_stand_in.stand_in_table_info (
    "schema" text, "table" text, diststyle text, size bigint, tbl_rows numeric(38, 0)
);
CREATE VIEW dbrover_redshift_stand_in.svv_table_info AS
    SELECT current_database()::text AS database, "schema", "table", diststyle, size, tbl_rows
    FROM dbrover_redshift_stand_in.stand_in_table_info;

CREATE SCHEMA dbrover_redshift_sales;
CREATE TABLE dbrover_redshift_sales.orders (
    id integer NOT NULL, customer_id integer, created_at timestamp, total numeric
);
COMMENT ON COLUMN dbrover_redshift_sales.orders.id IS 'the order''s id';
CREATE VIEW dbrover_redshift_sales.big_orders AS
    SELECT id FROM dbrover_redshift_sales.orders WHERE total > 100;
INSERT INTO dbrover_redshift_stand_in.stand_in_keys VALUES
    ('dbrover_redshift_sales', 'orders', 'id', 'az64', false, 2),
    ('dbrover_redshift_sales', 'orders', 'customer_id', 'az64', true, 0),
    ('dbrover_redshift_sales', 'orders', 'created_at', 'raw', false, 1);
INSERT INTO dbrover_redshift_stand_in.stand_in_table_info VALUES
    ('dbrover_redshift_sales', 'orders', 'KEY(customer_id)', 12, 1234);
