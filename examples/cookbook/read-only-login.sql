-- A login for reports, which may read the shop and change nothing: for the cookbook's "Make
-- production hard to change by accident". Run it as a user who may create roles, then give the
-- login a password of your own (`ALTER ROLE shop_reader PASSWORD '…'`, or **Edit…** on the role
-- in the explorer's roles folder).

-- ANCHOR: login
CREATE ROLE shop_reader LOGIN PASSWORD 'shop-reader';
GRANT USAGE ON SCHEMA shop TO shop_reader;
GRANT SELECT ON ALL TABLES IN SCHEMA shop TO shop_reader;
-- Tables made later in the schema, by the user running this, can be read too.
ALTER DEFAULT PRIVILEGES IN SCHEMA shop GRANT SELECT ON TABLES TO shop_reader;
-- ANCHOR_END: login
