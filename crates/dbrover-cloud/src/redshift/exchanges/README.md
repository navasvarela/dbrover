# Redshift's credentials API, replayed

Written from the Amazon Redshift API reference (`GetClusterCredentialsWithIAM`,
`GetClusterCredentials`) and the Redshift Serverless API reference (`GetCredentials`) on
2026-11-29, since there is no account to record from (`docs/cloud-data.md`, Testing C7 without
an account). The requests are what the SDK sends; the answers are the references' shapes.

Not known until C7's demo note is tried live:

- the user name a role gets from `GetClusterCredentialsWithIAM` (`IAMR:<role>` is assumed);
- the code and words of a refused sign-in (`ClusterNotFound` is the reference's; an IAM
  identity without `redshift:GetClusterCredentialsWithIAM` answers `AccessDenied`, whose words
  aren't shown);
- whether a connection outlives its password's expiry.
