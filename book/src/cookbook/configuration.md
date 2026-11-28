# Configuration

Recipes for setting up data sources the way real databases need them:

- [Reach a database through an SSH tunnel](ssh-tunnel.md): a server only a jump host can reach.
- [Keep a password in your password manager](password-command.md): no database password in
  DbRover's keychain or files.
- [Make production hard to change by accident](careful-production.md): a red, careful data
  source, and a login for reports that may only read.
- [Give a teammate your data sources, without your passwords](share-data-sources.md): an export
  with placeholders, imported on their machine.
