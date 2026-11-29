# The Redshift Data API, replayed

Written from the Redshift Data API reference (`ExecuteStatement`, `DescribeStatement`,
`GetStatementResult`, `CancelStatement`) on 2026-11-29, since there is no account to record
from (`docs/cloud-data.md`, Testing C7 without an account). A request's `"ClientToken": "*"`
expects a token, whatever it is: DbRover makes a new one for each submission.

Not known until C7's demo note is tried live:

- how dates, timestamps, `DECIMAL` and `SUPER` arrive (strings are assumed);
- the code and words of a statement refused for a session that has ended (`ValidationException`
  naming the session is assumed);
- whether `ResultRows` is `-1` for a statement without rows that changed none;
- the words of a statement Redshift stopped at `statement_timeout` (taken to be a cancel's).
