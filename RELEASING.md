# Releasing Crates

The `umi-pdm-messages`, `umi-pdm`, and `umi-pdm-tool` crates are released
together with a shared version, in dependency order:

1. `umi-pdm-messages`
2. `umi-pdm`
3. `umi-pdm-tool`

Publishing is automated by `.github/workflows/publish-crates.yaml`, which runs
on `crates/vX.Y.Z` tags.

## One-time setup

Configure trusted publishing on crates.io for each of the three crates. Open
the crate's **Settings** page and add a GitHub Actions publisher:

- Repository: `umi-eng/pdm`
- Workflow: `publish-crates.yaml`
- Environment: leave empty

See the [crates-io-auth-action](https://github.com/rust-lang/crates-io-auth-action)
README for background. No long-lived token is needed. To use a token instead,
remove the `rust-lang/crates-io-auth-action` step and set
`CARGO_REGISTRY_TOKEN: ${{ secrets.CARGO_REGISTRY_TOKEN }}` on the publish step.

## Release

1. Bump the version in all of these places:
   - `lib/messages/Cargo.toml`
   - `lib/pdm/Cargo.toml`
   - `tool/Cargo.toml`
   - `Cargo.toml` (the `umi-pdm-messages` and `umi-pdm` workspace dependencies)
2. Update `tool/CHANGELOG.md`.
3. Run `cargo check -p umi-pdm-messages -p umi-pdm -p umi-pdm-tool` and commit
   the updated `Cargo.lock`. On macOS, run this in the devcontainer.
4. Commit and push the changes.
5. Tag and push:

   ```sh
   git tag crates/vX.Y.Z
   git push origin crates/vX.Y.Z
   ```

The workflow runs the existing CI, then the pre-flight in
`scripts/publish-crates.sh`:

- requires a clean working tree;
- verifies the tag matches every crate version and internal dependency, and
  that the version is newer than the latest published version;
- regenerates and checks the DBC message sources;
- runs the crate tests;
- packages all three crates and builds the packaged sources together, so
  inter-crate breakage is caught before anything is published;
- dry-runs `cargo publish` for each crate whose dependencies are already
  published.

Only then does it publish, waiting for each version to appear in the index
before publishing the next crate.

## Retrying

crates.io versions are immutable. If a publish fails partway through, re-run
the failed workflow from the Actions tab. The script skips versions that are
already published and continues with the rest. Do not move the tag after a
partial publish. To dispatch manually, select the `crates/vX.Y.Z` tag in the
**Use workflow from** dropdown.

If the version was fully published, bump the version instead of reusing the
tag.

## Local dry run

The tests need Linux. On macOS, run the dry run in the devcontainer:

```sh
devcontainer exec --workspace-folder . -- \
  env CARGO_TARGET_DIR=/tmp/pdm-target \
  ./scripts/publish-crates.sh --dry-run X.Y.Z
```

On Linux:

```sh
./scripts/publish-crates.sh --dry-run X.Y.Z
```

The dry run performs every check but does not publish. To run the same
checks in CI, use **Run workflow** with `dry_run` enabled and select the
`crates/vX.Y.Z` tag.
