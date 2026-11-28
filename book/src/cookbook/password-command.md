# Keep a password in your password manager

The shop's database password belongs in your password manager, not in a second store. Have
DbRover ask the password manager for it on every connection, so it is never in DbRover's
keychain entries, its files or its history.

**You need:** the sample shop (`just shop`), and the program that reads your password store:
`security` on macOS (built in), `secret-tool` on Linux (`apt install libsecret-tools`), or your
password manager's own command line.

## Steps

1. Put the password in the store, under a name the command will look for. On macOS, in the
   login keychain:

   ```bash
   security add-generic-password -s dbrover-cookbook -a dbrover -w
   ```

   On Linux, in the Secret Service:

   ```bash
   secret-tool store --label "DbRover cookbook" service dbrover-cookbook user dbrover
   ```

   Each asks for the password: type `dbrover`.
2. Right-click **shop-postgres** in the explorer and choose **Edit…**.
3. Tick **Password from a command**. The **Password** field gives way to **Password command**,
   which takes the program, then each argument, **one per line**. On macOS:

   ```text
   security
   find-generic-password
   -s
   dbrover-cookbook
   -a
   {user}
   -w
   ```

   On Linux:

   ```text
   secret-tool
   lookup
   service
   dbrover-cookbook
   user
   {user}
   ```

   `{user}` is the data source's **User**, filled in when it connects.
4. Click **Test connection**, then **Save**.
5. Expand **shop-postgres** in the explorer. The first time, DbRover shows the command in full
   and asks **Run this command for a password?**; click **Run and connect**.

In `data_sources.toml`, the command is one list. On macOS:

```toml
{{#include ../../../examples/cookbook/configuration.toml:password-macos}}
```

On Linux:

```toml
{{#include ../../../examples/cookbook/configuration.toml:password-linux}}
```

## What you should see

The question shows the command as DbRover will run it, a line per argument. After **Run and
connect**, the data source connects without asking for a password, and its keychain entry, if it
had one, is no longer read. From then on the command runs on every connection without asking;
change it, even one argument, and DbRover asks again.

If the store has no such item, the connection stops with what the program said:

```text
could not get the password: security failed (exit status: 44): security: SecKeychainSearchCopyNext: The specified item could not be found in the keychain.
```

## Variations

- **1Password:** `op` `read` `op://Work/{host}/password`, after `op signin`.
- **HashiCorp Vault:** `vault` `kv` `get` `-field=password` `secret/db/{user}`.
- **A token that expires:** for Amazon RDS, Google Cloud SQL and Azure, choose **Sign in with**
  instead, which asks your cloud sign-in for a token (see
  [Signing in with a cloud account](../cloud.md#signing-in-with-a-cloud-account)).
- **The SSH password too:** an SSH tunnel's password or key passphrase stays in DbRover's
  keychain; only the database password comes from the command.

## See also

- [Password from a command](../data-sources.md#password-from-a-command): placeholders, the
  first-run question, and what happens when the command fails.
- [Passwords and the keychain](../data-sources.md#passwords-and-the-keychain)

*Walked through with DbRover 0.41 on 2026-11-28 on macOS, on the sample shop: the macOS command
up to the keychain's answer for an item it doesn't hold, and the connection with a stand-in
command that prints the password. Adding the item with `security add-generic-password`, and the
Linux, 1Password and Vault commands, weren't tried.*
