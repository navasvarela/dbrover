# Give a teammate your data sources, without your passwords

A new analyst joins and needs the shop's databases. Hand them your data sources in a file they
can import, or keep in the team's repository, with no password in it, and with the settings
that differ between machines left for each machine to fill in.

**You need:** the sample shop (`just shop`), and a second settings folder to stand in for your
teammate's machine.

## Steps

1. Group the data sources: right-click **shop-postgres** in the explorer, choose **Move to
   project › New project…**, name it `Shop` and click **Create**. The data source moves into
   it.
2. Make the settings that differ between machines placeholders: right-click **shop-postgres**,
   choose **Edit…**, and write `${SHOP_HOST}` as **Host**, `${SHOP_PORT}` as **Port** and
   `${SHOP_USER}` as **User**. Under each field, the dialog shows what it resolves to on this
   machine, or that the variable isn't set.
3. Choose **File › Export data sources…** and tick the project **Shop**: *1 data source
   chosen.* Click **Export…** and save the file as `shop-data-sources.toml`.
4. Play the teammate: start a second DbRover on an empty settings folder, with the variables
   set as their machine would:

   ```bash
   SHOP_HOST=localhost SHOP_PORT=55432 SHOP_USER=dbrover \
     just run --config-dir "$PWD/target/cookbook/teammate"
   ```

5. In it, choose **File › Import data sources…** and pick `shop-data-sources.toml`. The preview
   lists the project and its data source as **new**: *Imports 1 project and 1 data source.*
   Click **Import**, then **Close**.
6. Expand **shop-postgres** there. It asks for the password, since none was exported: type
   `dbrover`.

The export holds no password, only the data sources, their project and the placeholders. A
team's file with a second, read-only data source for reports looks like this:

```toml
{{#include ../../../examples/cookbook/team-data-sources.toml:export}}
```

## What you should see

The teammate's DbRover lists the project **Shop** with **shop-postgres** in it, and connects to
`localhost` port `55432` as `dbrover`, read from their own variables. Importing the same file
again changes nothing: every entry is matched by its id and starts on **Skip**.

## Variations

- **In the team's repository:** commit the exported file. After a `git pull` with changes,
  import it again: the preview shows each setting that differs, *this machine's value → the
  file's*, and **Update** takes it.
- **The whole settings folder in Git:** to share consoles, reports and queries too, keep the
  settings folder itself in a repository (see
  [Keeping your settings in Git](../files.md#keeping-your-settings-in-git)).
- **A password command:** it is exported, since it holds no secret, but on the teammate's
  machine it asks before it first runs.
- **SQLite and DuckDB files:** a file next to the exported file is written relative to it, so a
  repository holding both works wherever it is checked out.

## See also

- [Moving data sources to another machine](../sharing.md): the export, and every choice in the
  import preview.
- [Placeholders](../data-sources.md#placeholders-variable)
- [Projects](../explorer.md#projects)

*Walked through with DbRover 0.41 on 2026-11-28, on the sample shop.*
