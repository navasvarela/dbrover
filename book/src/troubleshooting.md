# Troubleshooting

## Where to look first

The **log console**, under the consoles, shows what DbRover did and what went wrong, with
the newest entries at the bottom. The drop-down on its left picks how much detail to show
(Error, Warn, Info, Debug, Trace); the search box filters entries by text; the bin icon clears
the list. It keeps the latest 10,000 entries.

The same entries, from DbRover itself and warnings from the libraries it uses, go to a log file
per day: see [Where DbRover keeps its files](files.md). Attach the day's file when you report a
problem; it never contains passwords.

## Connecting

**Test connection**, in the data source's dialog, is the quickest way to try a fix: it connects
with what the form holds, says what went wrong under the form, and saves nothing. Its message
starts with what DbRover was doing and ends with the server's own words, such as
*could not connect: … Connection refused*.

- ***Connection refused***: nothing answers at that host and port. The server isn't running,
  or the **Port** is wrong: PostgreSQL listens on 5432 unless told otherwise, MySQL on 3306, SQL
  Server on 1433, and the sample shop's PostgreSQL on 55432. For a server in Docker, check that
  its container is up and publishes the port.
- ***could not connect within 15s***: something is in the way; see
  [A connection takes long, then fails](#a-connection-takes-long-then-fails).
- ***password authentication failed for user …*** (PostgreSQL), ***Access denied for user
  …*** (MySQL, MariaDB) or ***Login failed for user …*** (SQL Server): the user or the password
  is wrong. Right-click the data source, choose **Edit…**, type the password again and click
  **Test connection**.
- ***database "…" does not exist***: the **Database** field names one the server hasn't got.
  Connect to `postgres`, the database every PostgreSQL server has, and the explorer lists the
  others.
- **It asks for the password each time:** **Save to keychain** was unticked when you typed it,
  or the keychain refused it. Tick it the next time you are asked; see
  [The keychain keeps asking](#the-keychain-keeps-asking).
- ***${NAME} is not set***: a field holds a [placeholder](data-sources.md#placeholders-variable)
  for an environment variable that DbRover doesn't have. An app opened from the Dock, the Finder
  or the Start menu, or started by an AI assistant's client, doesn't get the variables your
  terminal sets: start DbRover from that terminal, or write the value in the field.
- ***the connection was lost***: the server restarted, an administrator ended the session, or
  the network dropped. A console then says so in its toolbar; click **Reconnect**. Its open
  transaction, temporary tables and `SET`s went with the old session.

## A query fails

- ***relation "…" does not exist*** (PostgreSQL), ***no such table*** (SQLite) or ***Table …
  doesn't exist*** (MySQL): the name is misspelled, or the table is in another schema. Name the
  schema, `shop.products`, or set it for the console's session with
  `SET search_path = shop;` on PostgreSQL. The explorer shows which schema a table is in.
- **A query runs and runs:** **Cancel** (⌘.) stops it. To see what it is waiting for, open
  [Server activity](server-activity.md): another session's open transaction may hold a lock
  it needs.
- **The result is huge:** the grid loads 500 rows at a time, so a large result never fills the
  memory. To write every row to a file without loading the grid, use **Run to file…** (see
  [Exporting and copying rows](exporting.md#running-a-query-straight-to-a-file)).
- ***current transaction is aborted***: on PostgreSQL, a statement failed inside a transaction,
  which then only accepts a rollback. Click **Rollback**, and run again.

## TLS/SSL errors

The data source's **TLS** setting decides whether DbRover encrypts the connection (see
[Data sources](data-sources.md#tls)). The usual errors, and what to change:

- ***pg_hba.conf rejects connection … no encryption*** (or *no pg_hba.conf entry … SSL off*):
  the server only accepts encrypted connections and **TLS** is `disable`. Pick `require` or,
  better, `verify-full`.
- ***server does not support TLS***: **TLS** is `require` or `verify-full`, but the server
  has encryption turned off. Pick `prefer` or `disable` if the network is one you trust, such
  as a database in a local container, or turn TLS on in the server.
- ***invalid peer certificate: UnknownIssuer***: with `verify-full`, the certificate isn't
  signed by an authority DbRover trusts. Set **CA file** to your provider's or your company's
  authority certificate (a PEM file).
- ***certificate not valid for name …; certificate is only valid for …***: with
  `verify-full`, the certificate doesn't list the **Host** you typed. Use one of the names the
  message lists, often the one in the provider's connection string, instead of an IP address
  or an alias.
- ***could not read the CA file …*** or ***… holds no usable certificate***: the **CA file**
  is missing, or isn't a PEM file with a certificate in it (`-----BEGIN CERTIFICATE-----`).

Don't turn off encryption on a server just for DbRover.

## The keychain keeps asking

On macOS, the system asks whether DbRover may use the password it saved in your keychain the
first time DbRover reads it. **Always Allow** stops the questions, but macOS ties that answer to
the exact program. DbRover's builds aren't signed by Apple yet, so each update is a new program
to macOS, and it asks again; so does each build you make yourself from source.

DbRover reads the password each time it opens a connection: when the explorer connects, when a
console runs its first statement, and when you test a connection without typing the password.
If you deny access, the explorer and consoles ask for the password instead, saying the keychain
couldn't be read. Test connection, a report's run and an AI assistant can't ask, so they fail
with *could not read the saved password*.

To see or delete the saved passwords, open **Keychain Access** and search for `dbrover`. Each
entry's account is the ID of a data source in `data_sources.toml`.

On Linux, DbRover needs a running Secret Service (GNOME Keyring or KWallet) to save passwords.
Without one, saving a data source with a password fails with *could not store the
password*. Install and start one, such as `gnome-keyring`, or keep the password
elsewhere with a [password command](data-sources.md#password-from-a-command).

## A connection takes long, then fails

DbRover gives up on a connection attempt after 15 seconds and reports *could not connect within
15s*. Check the host and port, and that nothing (a VPN, a firewall) is in the way. Test
connection in the data source dialog is the quickest way to try again.

## SSH tunnels

- **"the SSH server … host key has changed … refusing to connect"**: the key the server presents
  isn't the one `~/.ssh/known_hosts` holds for it. That is what someone impersonating the server
  would look like, so DbRover never connects. If the server's key really changed (it was
  reinstalled, say), ask its administrator for the new fingerprint, remove the line the message
  names from `~/.ssh/known_hosts` (or run `ssh-keygen -R '[host]:port'`), and connect again to be
  asked about the new key.
- **"the SSH server refused to sign in … with the keys in the SSH agent"**: the agent holds no
  key the server accepts. `ssh-add -l` lists the agent's keys; `ssh-add` adds yours. On Windows,
  start the *OpenSSH Authentication Agent* service, or Pageant.
- **"could not use the SSH agent"**: no agent is running where DbRover can find it. An app started
  from the Dock or the Start menu may not see the `SSH_AUTH_SOCK` your terminal has; choose
  **Key file** instead.
- **"the SSH server could not forward to host:port"**: you signed in, but the SSH server can't
  reach the database at that address, or isn't allowed to forward there (`AllowTcpForwarding`
  and `PermitOpen` in its `sshd_config`). **Host** and **Port** are the database as the SSH
  server sees it.

## "unable to open database file" for SQLite

The file in the data source's **File** field doesn't exist, or DbRover can't read it. Connecting
never creates a SQLite file, so check the path, or pick the file with **Browse…** in the data
source dialog. To start a new database, use **New…** there (see
[Data sources](data-sources.md#adding-one)).

## "Can't read data sources"

`data_sources.toml` exists but isn't valid, usually after editing it by hand. DbRover shows the
error in the explorer and refuses to change the file until it is fixed, so nothing is lost.
Correct the file (the error says which line), then switch back to DbRover, which reads it again
when its window comes to the front.

## Cloud sign-in

Data sources that sign in with a cloud account use the sign-in already on your machine, which
expires. Sign in again in a terminal, then try again in DbRover:

- ***Couldn't sign in to AWS: …***: run `aws sso login` (with `--profile` for the data source's
  profile) or `aws configure`. ***No AWS region***: set **Region** on the data source, or a
  region in the profile.
- ***No Google Cloud sign-in was found***: run `gcloud auth application-default login`.
- ***az was not found in DbRover's PATH***: install the Azure CLI and run `az login`. An app
  started from the Dock or the Start menu may not have the folders your shell's profile adds to
  the path: start DbRover from a terminal to give it yours.

See [Cloud sign-in and costs](cloud.md) for what each sign-in needs.

## Dumps: "pg_dump was not found"

Dumps and restores run the database's own programs, which DbRover doesn't include. The message
says which version is needed and how to install it, such as `brew install postgresql@17`. A
program older than the server can't dump it. If the program is installed somewhere DbRover
doesn't look, give its path in **Settings › Dumps**. See
[Finding the programs](dump-restore.md#finding-the-programs).

## A report fails

- ***A report's run can't ask for a password***: a report runs in a process of its own, which
  can't show a dialog. Save the data source's password in the keychain, by connecting once with
  **Save to keychain** ticked, or use a password command or a cloud sign-in.
- **The report isn't listed:** it must be a `.toml` file in the reports folder (right-click
  **Reports**, **Open the reports folder**). After copying one in, come back to DbRover or click
  **Reload**. From the command line, `--config-dir` must name the same settings folder.
- ***… is running; one report runs at a time***: wait for the run, or stop it.
- **It stopped at a limit:** the message names the limit and where to raise it. Raise it in the
  report's file, or read less in the source's query. See [Limits](reports.md#limits).
- **Under cron:** cron starts with almost no environment. Give the full path to `dbrover`, pass
  `--config-dir`, set any variable a placeholder needs, and write `%` as `\%` in the crontab.
  [Last month's sales in Excel, every month](cookbook/monthly-sales.md) has a working line.

## An AI assistant doesn't see DbRover

- **Restart the client** after adding DbRover's entry: most clients read their configuration
  when they start.
- **Check the JSON:** the copied entry goes inside the client's `mcpServers`, beside any servers
  already there, not as a second `mcpServers`.
- **Run the command yourself:** copy the `command` and `args` from the entry and run them in a
  terminal, such as `dbrover mcp --project shop`. A problem is printed, such as *there is no
  project with the slug "shop"* or *the project "shop" is not allowed for MCP clients*; a
  healthy server prints nothing and waits. Stop it with Ctrl+C. The day's
  `logs/dbrover-mcp.*.log` (see [Where DbRover keeps its files](files.md)) has the rest.
- **The app moved:** the entry names the path DbRover had when you copied it. After moving an
  AppImage, or installing the app somewhere else, copy the configuration again.
- **A data source is missing** from what the assistant lists: engines with no read-only mode
  need an [MCP login](mcp.md#the-mcp-login), and the project's page in Settings warns about each
  one that lacks it.
- **Its queries fail to sign in:** the server can't ask for a password. Connect once in DbRover
  with **Save to keychain** ticked.

See [Connecting an AI assistant](mcp.md).

## DbRover won't open the first time

On macOS, "Apple could not verify DbRover" and on Windows "Windows protected your PC" are
expected while DbRover's builds aren't signed yet: [Install and first launch](install.md) says
how to open it.

## The status bar says the engine stopped

The engine is the part of DbRover that talks to databases. If it stops, nothing can connect or
run, and the reason is in the log console and the log file. Restart DbRover; if it happens
again, please report it with the day's log file.

## "keymap.toml: N problems" in the status bar

Some lines of `keymap.toml` couldn't be used: an unknown action, a shortcut that can't be read,
or a shortcut two actions share. Click the message to open **Settings › Keymap**, which lists
each problem; fix the file and click **Reload**. Everything else in the file still applies.

## "actions.toml: N problems" in the status bar

The same for `actions.toml`, `snippets.toml`, `theme.toml` or `exports.toml`: an entry that couldn't be used was
skipped, and the rest of the file applies. Click the message to see each problem (for
`actions.toml`, on **Settings › Custom actions**; for `exports.toml`, on **Settings › Exports**), fix the file and click **Reload**. For `theme.toml` it can also be a colour that leaves some text too faint to
read; that colour still applies. See [Actions, snippets and themes](customising.md).

## A password command fails

Connecting shows what the command wrote to standard error after its exit status. Run the same
command in a terminal to see it for yourself: most failures are a sign-in that has expired
(`aws sso login`, `gcloud auth login`, `op signin`). A program "not found" is the `PATH`, below:
write its full path on the command's first line. See
[Password from a command](data-sources.md#password-from-a-command).

## A command action says its program "was not found"

DbRover looked for the program in the folders of its `PATH`, which the window lists. A Mac app
opened from the Finder doesn't get the `PATH` your shell sets, so programs installed with
Homebrew aren't on it. Write the program's full path in `actions.toml` (`which jq` in a terminal
prints it) and click **Reload**. See [Commands](customising.md#on-a-mac-and-on-windows).

## An exported CSV looks wrong in Excel

- **Accents and other letters are garbled** (`JosÃ©` for `José`): Excel reads a UTF-8 CSV file
  as UTF-8 only if it starts with a byte order mark. Export as **CSV for Excel**, which adds it.
- **Each line is in one column**: Excel expects your language's list separator, a semicolon in
  much of Europe. Choose **CSV for Excel**, then **Semicolon** as the separator, or import the
  file with Excel's **Data › From Text/CSV**, which asks.
- **Ids turned into numbers like `1.23457E+15`, or zip codes lost their leading zeros**: Excel
  guesses each CSV value's type when it opens the file. Export as **Excel** instead: DbRover
  writes ids, codes and long numbers as text, and only plain numbers and dates as numbers and
  dates. See [Typed cells in Excel and Parquet](exporting.md#typed-cells-in-excel-and-parquet).

## The panels are in a mess

**View → Reset layout** puts every panel back where it started. If you closed the Welcome tab,
this brings it back too.

## Reporting a problem

**Help › Report a problem…** opens a new bug report on GitHub in your browser, with DbRover's
version, the commit it was built from and your system (such as `macOS, aarch64`) filled in.
Nothing else goes with it. Add your system's version, what you did, what happened and what you
expected, and attach the day's log file (see [Where to look first](#where-to-look-first)).
Issues are public: read the log first and leave out anything you'd rather not post, such as
host names or the text of your queries.

Without DbRover at hand, open an issue at
[github.com/navasvarela/dbrover/issues](https://github.com/navasvarela/dbrover/issues/new/choose)
and copy the version from **Help › About DbRover › Copy version**, or from `dbrover --version`
in a terminal.

For a question rather than a problem, such as how to do something or whether something is
expected, **Help › Ask a question…** starts a discussion in the Q&A category of
[GitHub Discussions](https://github.com/navasvarela/dbrover/discussions). Ideas for new
features are welcome there too, or as a feature request in the issues.
