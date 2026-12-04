# Operations

Recipes for looking after a database while people use it:

- [Last night's dump, restored into a scratch database](nightly-dump.md): a saved dump on a
  schedule, and yesterday's rows to compare with today's.
- [Find the session that blocks everyone, and stop it](blocking-session.md): a transaction left
  open, found in **Server activity** and ended.
- [Check a migration before it reaches production](check-a-migration.md): a release's schema
  compared with today's, and its script tried and rolled back.
