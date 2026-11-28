# Amazon RDS and Aurora with IAM sign-in

*Not tried against AWS yet: no step of this recipe has run on a real RDS instance or Aurora
cluster. The steps follow the reference chapters, which were built against AWS's documented
behaviour. See [What to check first](#what-to-check-first).*

The shop's database runs on Aurora PostgreSQL, and the team signs in to AWS already. Connect
with a short-lived token from that sign-in instead of a database password, so there is no
password to keep, rotate or leak.

**You need:** an RDS PostgreSQL instance or Aurora cluster with IAM database authentication
turned on, a database user you may grant to, an AWS profile on your machine that may call
`rds-db:connect` for that user, and AWS's certificate bundle, `global-bundle.pem`, from the RDS
documentation's "Using SSL/TLS" page.

## Steps

1. Let the database user sign in with IAM. As a user who may grant roles:

   ```sql
   CREATE ROLE reader LOGIN;
   GRANT rds_iam TO reader;
   GRANT USAGE ON SCHEMA shop TO reader;
   GRANT SELECT ON ALL TABLES IN SCHEMA shop TO reader;
   ```

2. Sign in to AWS as you usually do, such as `aws sso login --profile shop`.
3. Click **+** and choose **Amazon Web Services › Amazon RDS or Aurora PostgreSQL**. Fill in
   **Host** with the instance's endpoint, or the cluster's reader endpoint for reports,
   **Database** `shop` and **User** `reader`.
4. Set **TLS** to `verify-full` and choose `global-bundle.pem` as the **CA file**.
5. Choose **Sign in with** **AWS IAM**, with **Profile** `shop` and the database's **Region**.
   No password is asked for or kept.
6. Pick red, **Make it careful**, and click **Test connection**, then **Save**.

In `data_sources.toml`:

```toml
{{#include ../../../examples/cookbook/cloud.toml:rds}}
```

## What you should see

**Test connection** connects, and so does every console and the explorer, each with a token
DbRover signs on your machine from the profile's credentials, as
`aws rds generate-db-auth-token` does. Nothing is sent to AWS to make it, and no token is kept:
the next connection signs a new one, so an expired token is never reused. A connection already
open stays open after its token expires.

When the profile's sign-in has expired, connecting fails with AWS's message; sign in again
(`aws sso login`) and reconnect.

## Variations

- **MySQL or Aurora MySQL:** **Amazon RDS or Aurora MySQL**, and a user made with
  `CREATE USER reader IDENTIFIED WITH AWSAuthenticationPlugin AS 'RDS'`. MySQL needs TLS for
  IAM sign-in.
- **Through a bastion:** an [SSH tunnel](ssh-tunnel.md), with **Host** still the instance's own
  endpoint, since the token is signed for it.
- **A token from a command instead:** a [password command](password-command.md) running
  `aws rds generate-db-auth-token`, for a setup **Sign in with** doesn't cover.
- **Google Cloud SQL and Azure:** **Sign in with** has **Google Cloud** and **Microsoft Entra
  ID** too (see [Signing in with a cloud account](../cloud.md#signing-in-with-a-cloud-account)).

## What to check first

On a real instance, in this order:

- **Test connection** with IAM, to an RDS PostgreSQL instance and to an Aurora cluster's reader
  endpoint;
- TLS `require`, then `verify-full` with the bundle;
- a profile from IAM Identity Center, after its sign-in has expired;
- the same with Aurora MySQL.

## See also

- [Cloud sign-in and costs](../cloud.md#aws-iam): the profile, the region, and the grants.
- [Amazon Web Services](../aws.md): RDS, Aurora and Redshift, and what wasn't tried.
