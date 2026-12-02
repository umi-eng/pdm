#!/usr/bin/env bash
#
# Publish the umi-pdm crates to crates.io in dependency order.
#
# Usage: scripts/publish-crates.sh [--dry-run] [VERSION]
#
# VERSION defaults to the version in the workspace manifests, or to the
# crates/vX.Y.Z tag when run from GitHub Actions.
#
# The script is idempotent: versions already on crates.io are skipped, so a
# failed run can be re-run to finish the remaining crates.

set -euo pipefail

readonly CRATES=(umi-pdm-messages umi-pdm umi-pdm-tool)
readonly USER_AGENT="umi-pdm-release (https://github.com/umi-eng/pdm)"

DRY_RUN=false
VERSION=""

usage() {
  cat <<'EOF'
Usage: scripts/publish-crates.sh [--dry-run] [VERSION]

Publishes umi-pdm-messages, umi-pdm, and umi-pdm-tool to crates.io in
dependency order. VERSION defaults to the workspace version, or to the
crates/vX.Y.Z tag in GitHub Actions.

  --dry-run   Run all pre-flight checks without publishing.
  -h, --help  Show this help.
EOF
}

info() { printf '==> %s\n' "$*"; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }

while [[ $# -gt 0 ]]; do
  case "$1" in
    --dry-run) DRY_RUN=true; shift ;;
    -h|--help) usage; exit 0 ;;
    -*) die "unknown option: $1" ;;
    *) VERSION="$1"; shift ;;
  esac
done

[[ -f Cargo.toml && -d lib/messages ]] || die "run this script from the repository root"
command -v jq >/dev/null || die "jq is required"

crate_version() {
  cargo metadata --no-deps --format-version 1 --locked \
    | jq -r --arg name "$1" '.packages[] | select(.name == $name) | .version'
}

dep_req() {
  cargo metadata --no-deps --format-version 1 --locked \
    | jq -r --arg pkg "$1" --arg dep "$2" \
      '.packages[] | select(.name == $pkg) | .dependencies[] | select(.name == $dep) | .req'
}

cargo_target_dir() {
  cargo metadata --no-deps --format-version 1 --locked \
    | jq -r '.target_directory'
}

index_path() {
  local name="$1" len="${#1}"
  if (( len == 1 )); then
    printf '1/%s' "$name"
  elif (( len == 2 )); then
    printf '2/%s' "$name"
  elif (( len == 3 )); then
    printf '3/%s/%s' "${name:0:1}" "$name"
  else
    printf '%s/%s/%s' "${name:0:2}" "${name:2:2}" "$name"
  fi
}

index_versions() {
  curl -fsS --retry 3 -H "User-Agent: $USER_AGENT" \
    "https://index.crates.io/$(index_path "$1")" 2>/dev/null || true
}

is_published() {
  index_versions "$1" | grep -Fq "\"vers\":\"$2\""
}

latest_published() {
  index_versions "$1" \
    | grep -o '"vers":"[^"]*"' \
    | cut -d'"' -f4 \
    | sort -V \
    | tail -n1 \
    || true
}

wait_for_index() {
  local crate="$1" version="$2" attempt
  for attempt in {1..60}; do
    if is_published "$crate" "$version"; then
      return 0
    fi
    sleep 5
  done
  die "timed out waiting for $crate $version to appear in the crates.io index"
}

if [[ -z "$VERSION" ]]; then
  if [[ "${GITHUB_REF_NAME:-}" == crates/v* ]]; then
    VERSION="${GITHUB_REF_NAME#crates/v}"
  else
    VERSION="$(crate_version umi-pdm-messages)"
  fi
fi

[[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] \
  || die "invalid version '$VERSION' (expected X.Y.Z)"

info "Releasing version $VERSION"

# The release tag must match every crate version.
for crate in "${CRATES[@]}"; do
  actual="$(crate_version "$crate")"
  [[ "$actual" == "$VERSION" ]] \
    || die "$crate is version $actual, but the release version is $VERSION"
done

# Internal dependencies must point at the version being released, otherwise
# the published crates would resolve to an older release.
check_dep() {
  local pkg="$1" dep="$2" req
  req="$(dep_req "$pkg" "$dep")"
  [[ "$req" == "^$VERSION" || "$req" == "=$VERSION" || "$req" == "$VERSION" ]] \
    || die "$pkg depends on $dep '$req', expected '$VERSION'"
}
check_dep umi-pdm umi-pdm-messages
check_dep umi-pdm-tool umi-pdm

# Publishing requires a clean working tree.
if ! git diff --quiet || ! git diff --cached --quiet; then
  die "working tree has uncommitted changes; commit or stash them first"
fi

# The generated DBC sources are checked in. Force build.rs to run and make
# sure the committed files are current.
info "Checking generated message sources"
cargo clean -p umi-pdm-messages
cargo build --locked -p umi-pdm-messages
if ! git diff --quiet -- lib/messages/src; then
  die "generated message sources are out of date; commit the regenerated files"
fi

info "Running tests"
cargo test --locked -p umi-pdm-messages -p umi-pdm -p umi-pdm-tool

# Package without verification: the registry does not have the new versions
# yet, so cargo cannot verify the dependent crates against crates.io.
info "Packaging crates"
cargo package --no-verify --locked \
  -p umi-pdm-messages -p umi-pdm -p umi-pdm-tool

# Verify the packaged crates build together. This is the check that catches
# inter-crate breakage before anything is published.
info "Verifying packaged crates together"
verify_dir="$(mktemp -d)"
trap 'rm -rf "$verify_dir"' EXIT
target_path="$(cargo_target_dir)"
for crate in "${CRATES[@]}"; do
  mkdir -p "$verify_dir/$crate"
  tar -xzf "$target_path/package/$crate-$VERSION.crate" \
    -C "$verify_dir/$crate" --strip-components=1
done
cat > "$verify_dir/Cargo.toml" <<EOF
[workspace]
resolver = "2"
members = ["umi-pdm-messages", "umi-pdm", "umi-pdm-tool"]

[patch.crates-io]
umi-pdm-messages = { path = "umi-pdm-messages" }
umi-pdm = { path = "umi-pdm" }
EOF
cp Cargo.lock "$verify_dir/Cargo.lock"
(
  cd "$verify_dir"
  cargo check --workspace --all-targets
)

# Dry-run each crate whose internal dependencies are already published. On a
# fresh release only the first crate can be checked against crates.io; the
# packaged-crates check above covers the rest.
for crate in "${CRATES[@]}"; do
  if is_published "$crate" "$VERSION"; then
    continue
  fi

  latest="$(latest_published "$crate")"
  if [[ -n "$latest" ]] \
    && [[ "$(printf '%s\n%s\n' "$latest" "$VERSION" | sort -V | tail -n1)" != "$VERSION" ]]; then
    die "$crate $VERSION is not newer than the latest published version $latest"
  fi

  case "$crate" in
    umi-pdm-messages) deps_ready=true ;;
    umi-pdm) deps_ready="$(is_published umi-pdm-messages "$VERSION" && echo true || echo false)" ;;
    umi-pdm-tool) deps_ready="$(is_published umi-pdm "$VERSION" && echo true || echo false)" ;;
  esac
  if [[ "$deps_ready" == true ]]; then
    info "Dry-run publishing $crate"
    cargo publish --dry-run --locked -p "$crate"
  fi
done

# Refuse to silently do nothing when every crate is already published.
if ! $DRY_RUN; then
  unpublished=false
  for crate in "${CRATES[@]}"; do
    if ! is_published "$crate" "$VERSION"; then
      unpublished=true
      break
    fi
  done
  $unpublished || die "all crates are already published at $VERSION; bump the version"
fi

for crate in "${CRATES[@]}"; do
  if is_published "$crate" "$VERSION"; then
    info "Skipping $crate $VERSION (already published)"
    continue
  fi

  if $DRY_RUN; then
    info "Would publish $crate $VERSION"
    continue
  fi

  [[ -n "${CARGO_REGISTRY_TOKEN:-}" ]] \
    || die "CARGO_REGISTRY_TOKEN is not set"

  info "Publishing $crate $VERSION"
  for attempt in 1 2 3; do
    if cargo publish --locked -p "$crate"; then
      break
    fi
    if is_published "$crate" "$VERSION"; then
      info "$crate $VERSION was published despite the error"
      break
    fi
    [[ "$attempt" -lt 3 ]] || die "failed to publish $crate $VERSION"
    info "Retrying $crate in 30s (attempt $((attempt + 1))/3)"
    sleep 30
  done

  info "Waiting for $crate $VERSION in the index"
  wait_for_index "$crate" "$VERSION"
done

if $DRY_RUN; then
  info "Dry run complete; nothing was published"
else
  info "Published $VERSION"
fi
