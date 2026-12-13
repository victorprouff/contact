# Changelog

All notable changes to this project are documented in this file.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/)
and the project uses [Semantic Versioning](https://semver.org/) (see
[RELEASING.md](RELEASING.md) for what counts as a breaking change).

## [Unreleased]

### Added

- Contact form service: strict validation, relay through an existing SMTP
  account, `Reply-To` set to the visitor.
- `forms.toml` form definitions shared with the static site; default form
  (name, email, message).
- Anti-spam: honeypot, signed time-stamped token, per-IP rate limit, origin
  check.
- Works without JavaScript (303 redirect); JSON responses on request.
- Hugo module (`contact-form` shortcode and partial) and `contact render`
  command for other static site generators.
- `scratch`-based Docker image for amd64 and arm64.
