#!/usr/bin/env bash
# Release helper. Two steps, because main is protected (changes go through PRs):
#
#   scripts/release.sh prepare 0.2.0   # branch release/v0.2.0: bump version + CHANGELOG
#   (open the PR, let CI pass, merge)
#   scripts/release.sh tag 0.2.0       # tag the merged commit on main, push the tag
#
# Pushing the vX.Y.Z tag triggers .github/workflows/release.yml.
set -euo pipefail

cd "$(dirname "$0")/.."

die() { echo "error: $*" >&2; exit 1; }
usage() { sed -n '2,8p' "$0" | sed 's/^# \{0,1\}//'; exit 2; }

[ $# -eq 2 ] || usage
cmd="$1" version="${2#v}"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]] || die "not a semantic version: $version"
tag="v$version"

current_version() { sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1; }
require_clean() { [ -z "$(git status --porcelain)" ] || die "working tree is not clean"; }

prepare() {
  require_clean
  git rev-parse -q --verify "refs/tags/$tag" >/dev/null && die "tag $tag already exists"
  grep -q '^## \[Unreleased\]' CHANGELOG.md || die "CHANGELOG.md has no [Unreleased] section"
  local notes
  notes="$(awk '/^## \[Unreleased\]/ { f = 1; next } f && /^## \[/ { exit } f' CHANGELOG.md | grep -v '^\s*$' || true)"
  [ -n "$notes" ] || die "the [Unreleased] section of CHANGELOG.md is empty: describe the changes first"

  git fetch -q origin main
  git switch -q -c "release/$tag" origin/main

  sed -i "0,/^version = \".*\"$/s//version = \"$version\"/" Cargo.toml
  cargo update -q --workspace --offline 2>/dev/null || cargo update -q --workspace
  sed -i "s/^## \[Unreleased\]$/## [Unreleased]\n\n## [$version] - $(date +%Y-%m-%d)/" CHANGELOG.md

  cargo test -q --locked >/dev/null
  git commit -q -am "Release $tag"
  echo "Branch release/$tag is ready (version $(current_version))."
  echo "Next: git push -u origin release/$tag, open the PR, merge it once CI passes,"
  echo "then run: scripts/release.sh tag $version"
}

tag_release() {
  require_clean
  git fetch -q --tags origin main
  git rev-parse -q --verify "refs/tags/$tag" >/dev/null && die "tag $tag already exists"
  local cargo_version
  cargo_version="$(git show origin/main:Cargo.toml | sed -n 's/^version = "\(.*\)"$/\1/p' | head -1)"
  [ "$cargo_version" = "$version" ] || die "origin/main is at version $cargo_version, not $version (was the release PR merged?)"
  grep -q "^## \[$version\]" <<<"$(git show origin/main:CHANGELOG.md)" || die "CHANGELOG.md on origin/main has no $version section"

  git tag -a "$tag" -m "Release $tag" origin/main
  git push origin "$tag"
  echo "Tag $tag pushed: the release workflow is running."
  echo "Follow it with: gh run watch \$(gh run list --workflow release.yml --limit 1 --json databaseId --jq '.[0].databaseId')"
}

case "$cmd" in
  prepare) prepare ;;
  tag) tag_release ;;
  *) usage ;;
esac
