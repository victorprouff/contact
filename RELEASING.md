# Releasing

Versions follow [Semantic Versioning](https://semver.org/). The version lives
in one place, `Cargo.toml`. Each release has:

- a git tag `vX.Y.Z` (and `hugo/vX.Y.Z` for the Hugo module, added
  automatically);
- Docker images `ghcr.io/victorprouff/contact:X.Y.Z`, `:X.Y`, `:X` (from 1.0
  on) and `:latest`, for `linux/amd64` and `linux/arm64`;
- a GitHub release whose notes come from `CHANGELOG.md`.

## What is a breaking change?

The public interface of this project is everything a user configures or
depends on:

- the `forms.toml` schema (keys, types, defaults);
- environment variables;
- the HTTP API (routes, status codes, error codes, JSON shape);
- the generated HTML (element structure, `contact-*` classes, field ids),
  since users style it;
- CLI commands.

Removing or changing any of these is a **major** change (a **minor** one while
the version is `0.x`). Adding something compatible is a **minor** change; a fix
is a **patch**.

## Steps

1. While working, add entries under `## [Unreleased]` in `CHANGELOG.md`, in
   the same pull request as the change.
2. Prepare the release. This creates a `release/vX.Y.Z` branch that bumps
   `Cargo.toml` and `Cargo.lock` and dates the changelog section:

   ```bash
   scripts/release.sh prepare X.Y.Z
   git push -u origin release/vX.Y.Z
   gh pr create --fill
   ```

3. Merge the pull request once CI passes.
4. Tag the merged commit:

   ```bash
   scripts/release.sh tag X.Y.Z
   ```

   The `Release` workflow checks that the tag matches `Cargo.toml` and the
   changelog, runs the whole CI again, publishes the multi-architecture image,
   tags the Hugo module and creates the GitHub release.

A version with a suffix (`X.Y.Z-rc.1`) is published as a pre-release: only the
exact image tag is pushed, not `latest`.
