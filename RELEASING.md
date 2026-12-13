# Releasing

Releases are made from GitHub, with one click. Nothing runs locally.

## Make a release

1. Open **Actions → Release → Run workflow** (on `main`).
2. Pick the kind of release:
   - `patch`: bug fixes only (`1.2.3` → `1.2.4`);
   - `minor`: new compatible features (`1.2.3` → `1.3.0`);
   - `major`: breaking changes (`1.2.3` → `2.0.0`).

   For the very first release, pick `minor` to get `0.1.0`.
3. Click **Run workflow**.

The workflow then:

1. computes the next version from the latest `vX.Y.Z` tag;
2. runs the whole CI again;
3. builds the image natively for `linux/amd64` and `linux/arm64`, with the
   version embedded (`contact --version`);
4. publishes `ghcr.io/victorprouff/contact:X.Y.Z`, `:X.Y`, `:X` (from 1.0
   on) and `:latest`;
5. creates the `vX.Y.Z` tag and the GitHub release;
6. tags the Hugo module `hugo/vX.Y.Z`.

If any step fails, nothing is tagged: fix the problem and run it again.

## The version

The git tag is the **single source of truth**. `Cargo.toml` stays at
`0.0.0`, and a local build reports `contact dev`.

## Release notes

Release notes are generated from the titles of the pull requests merged since
the previous release, grouped by label (see [.github/release.yml](.github/release.yml)):

| Label | Section |
|---|---|
| `breaking` | ⚠️ Breaking changes |
| `enhancement` | ✨ New features |
| `bug` | 🐛 Bug fixes |
| `documentation` | 📝 Documentation |
| `skip-changelog` | left out |
| anything else | Other changes |

So: give pull requests a clear title and the right label.

## What is a breaking change?

The public interface of this project is everything a user configures or
depends on:

- the `forms.toml` schema (keys, types, defaults);
- environment variables;
- the HTTP API (routes, status codes, error codes, JSON shape);
- the generated HTML (element structure, `contact-*` classes, field ids),
  since users style it;
- CLI commands.

Removing or changing any of these is a breaking change: label the pull
request `breaking` and release it as `major` (or `minor` while the version is
`0.x`). Adding something compatible is a `minor` release; a fix is a `patch`.
