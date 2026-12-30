# Update signing

- `sign-updates.sh` signs the packages installed copies update themselves with. The `sign` job
  of `.github/workflows/release.yml` runs it.
- `throwaway.key` and `throwaway.key.pub` are a key pair for dry runs of that job, on pull
  requests too, so signing is tried without the real key. It was made with `cargo packager signer
  generate`, as the real one was, and its password is `throwaway`. **DbRover doesn't trust it**, and
  being public it must never sign anything that is released.

The real key is a repository secret; see *Updates* in [docs/releasing.md](../../docs/releasing.md).
