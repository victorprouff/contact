# contact

**English** · [Français](README.fr.md)

A small service, written in Rust, that adds a **contact form** to a static
site (Hugo or any other generator). It receives the form, validates it
strictly and emails it to you **through your existing SMTP account**. It does
one thing, and does it well.

- **Lightweight**: 4 MB Docker image (a static binary on `scratch`), under
  1 MB of RAM when idle.
- **No JavaScript required**: a plain `<form method="post">` that redirects
  to your thank-you page.
- **Anti-spam without third parties**: a honeypot field, a signed
  time-stamped token, a per-IP rate limit and an origin check.
- **No storage**: no database. Nothing is kept or logged: neither message
  content nor IP addresses.
- **Single source of truth**: `forms.toml` describes your forms. The service
  validates against it, and Hugo reads it to generate the HTML.

## How it works

```
browser ──POST /api/contact/main──▶ reverse proxy ──▶ contact ──SMTP──▶ your mailbox
        ◀──303 → /thanks/─────────
```

The email is sent from **your** address, which keeps deliverability good. The
visitor is set as `Reply-To`, so you just hit "Reply".

## Setup

### 1. Describe the form: `data/forms.toml` in your site's repository

```toml
[main]
subject = "New message from the website"
redirect = "/thanks/"
error_redirect = "/error/"
```

That is enough: without `fields`, you get name + email + message. A complete
example (select, checkbox, several forms) is in
[examples/forms.toml](examples/forms.toml).

This file holds **no secrets**. If the repository is public, recipients
(`to`) and allowed origins (`allowed_origins`) can stay in the environment
(`CONTACT_TO`, `CONTACT_ALLOWED_ORIGINS`).

> Default labels and texts are in French ("Nom", "Envoyer"…). Set `label` on
> each field and `submit_label` on the form to use your own language.

### 2. Add the service to `docker-compose.yml`

```yaml
contact:
  image: ghcr.io/victorprouff/contact:0.1   # see "Versions"
  restart: unless-stopped
  env_file: .env.contact
  volumes:
    # Long syntax: if the file is missing, Compose stops with an error
    # instead of silently creating an empty directory in its place.
    - type: bind
      source: ./site/data/forms.toml
      target: /etc/contact/forms.toml
      read_only: true
      bind:
        create_host_path: false
  read_only: true
  cap_drop: [ALL]
  security_opt: ["no-new-privileges:true"]
  mem_limit: 32m
```

The `source` path is relative to the `docker-compose.yml` file: adapt it to
your layout (`./data/forms.toml` if your Hugo site is at the root of the
repository).

SMTP secrets go in `.env.contact` (see
[examples/contact.env](examples/contact.env)). A complete example with Caddy:
[examples/docker-compose.yml](examples/docker-compose.yml).

### 3. Route `/api/contact/` to the service

With Caddy:

```
handle /api/contact/* {
	reverse_proxy contact:8080
}
```

For nginx, see [examples/nginx.conf](examples/nginx.conf). The site and the
API share the same domain, so there is no CORS to configure.

### 4. Add the form to your site

#### 4a. Install the Hugo component (pick **one** option)

Requires Hugo 0.156 or later.

**Option 1: Hugo module.** This needs [Go](https://go.dev/dl/) and Git, on
your machine and on whatever builds the site (the official
`ghcr.io/gohugoio/hugo` image has both). Your site must itself be a Hugo
module, that is have a `go.mod` file; if it doesn't, initialise it once:

```bash
hugo mod init github.com/<you>/<your-site>
```

Then add to `hugo.toml`:

```toml
[module]
  [[module.imports]]
    path = "github.com/victorprouff/contact/hugo"
```

and pin a version:

```bash
hugo mod get github.com/victorprouff/contact/hugo@v0.1.0
```

Commit `go.mod` and `go.sum`. To upgrade later, run `hugo mod get` again with
the new version.

> Without `go.mod`, Hugo looks for the module in `themes/` and fails with
> `module "github.com/victorprouff/contact/hugo" not found in ".../themes/..."`.
>
> `hugo mod init` writes the `go` version of the Go it runs with. That line is
> only a minimum and your site holds no Go code: if the machine that builds the
> site has an older Go, lower it (for example `go 1.22`).

**Building without Go.** If whatever builds your site has no Go (a Hugo
Docker image without it, a CI runner…), the build fails with
`we found a go.mod file in your project, but you need to install Go to use it`.
Vendor the module once, on a machine that has Go:

```bash
hugo mod vendor
```

and commit the `_vendor/` folder it creates. Hugo then uses that copy: the
build needs neither Go nor network access. Run `hugo mod vendor` again after
each `hugo mod get`.

**Option 2: copy the files.** No Go needed. Copy the *contents* of this
repository's `hugo/` folder into your site's `themes/contact/` (you should
end up with `themes/contact/layouts/…`), then add `contact` to `theme`,
next to your current theme if you have one:

```toml
theme = ["your-theme", "contact"]
```

#### 4b. Insert the form (both options)

In any page:

```markdown
{{< contact-form >}}            <!-- the "main" form -->
{{< contact-form "quote" >}}    <!-- another form from forms.toml -->
```

Or in a template: `{{ partial "contact-form.html" (dict "id" "main") }}`.
The API path can be changed with `params.contact.endpoint` (default
`/api/contact`).

#### 4c. Create the result pages (both options)

Create the pages used by `redirect` and `error_redirect`, for example
`content/thanks.md` and `content/error.md`. The error page receives
`?error=<code>&field=<field>`. With Hugo, put the `contact-error` shortcode in
it to show a message matching the error:

```markdown
{{< contact-error >}}            <!-- errors of the "main" form -->
{{< contact-error "quote" >}}
```

It shows, for example, "Le champ « Email » est obligatoire…", using the
field's `label` from `forms.toml`. The page being static, a small script picks
the message; without JavaScript, or for an unexpected error, a generic message
stays. Nothing from the URL is displayed as is.

Messages are in French by default. Override any of them in your site
configuration (`{field}` is replaced by the field's label):

```toml
[params.contact.messages]
_fallback = "Your message could not be sent. Go back to the previous page and try again."
_field = "this field"
missing_field = "The “{field}” field is required. Go back to fill it in."
too_long = "The “{field}” field is too long. Go back to shorten it."
invalid_characters = "The “{field}” field contains characters that are not allowed. Go back to fix it."
invalid_email = "This email address is not valid. Go back to fix it."
invalid_url = "This web address is not valid: it must start with https://. Go back to fix it."
invalid_tel = "This phone number is not valid. Go back to fix it."
invalid_choice = "The choice for “{field}” is not valid. Go back to fix it."
rate_limited = "Too many messages were sent from your connection. Try again in an hour."
too_fast = "The form was sent too quickly. Go back, wait a few seconds, then send it again."
token_expired = "The form page has expired. Reload it, then send the form again."
token_missing = "Reload the form page, then send it again. JavaScript must be enabled."
token_invalid = "Reload the form page, then send it again."
send_failed = "A technical problem prevented sending. Try again later."
```

#### Other generators or plain HTML

Skip 4a and 4b: the binary prints exactly the same HTML, which you paste into
your page. Then do 4c.

```bash
docker run --rm --mount type=bind,src="$PWD/data/forms.toml",dst=/etc/contact/forms.toml,readonly ghcr.io/victorprouff/contact:0.1 render main
```

#### Styling

The form comes with a light default style: centred, at most 36rem wide,
full-width fields, and colours inherited from your site (so it works on dark
themes). Every rule is wrapped in `:where()`, so it has zero specificity:
any rule of your own wins. To tweak it, set its variables:

```css
.contact-form { --contact-accent: #e11d48; --contact-radius: 0; max-width: 48rem; }
```

To drop it entirely, use `contact render main --no-style`, or with Hugo:

```toml
[params.contact]
  style = false
```

With Hugo, you can also replace it with your own `assets/contact-form.css`.
The markup uses plain classes (`contact-form`, `contact-field`,
`contact-field-<name>`, `contact-submit`).

## `forms.toml` reference

Each top-level table defines a form, named by its identifier (`a-z`, `0-9`,
`-`, `_`).

| Key | Default | Purpose |
|---|---|---|
| `to` | `CONTACT_TO` | Recipient(s): a string or a list |
| `allowed_origins` | `CONTACT_ALLOWED_ORIGINS` | Allowed origins (`https://example.com`) |
| `subject` | `Nouveau message (<id>)` | Email subject |
| `subject_field` | — | Field whose value is appended to the subject |
| `confirm_subject` | — | Confirmation email subject| 
| `confirm_body` | — | Confirmation email body |
| `redirect` | minimal page | Redirect after a successful submission |
| `error_redirect` | minimal page | Redirect on error (`?error=…&field=…`) |
| `token` | `optional` | `required` (JavaScript needed), `optional` (checked when present), `off` |
| `min_seconds` / `max_seconds` | `3` / `86400` | Accepted token age |
| `rate_limit` | `5` | Max submissions per IP per hour |
| `honeypot` | `website` | Name of the honeypot field |
| `submit_label` | `Envoyer` | Button text |
| `fields` | name, email, message | List of fields (see below) |

For each field (`[[<id>.fields]]`):

| Key | Default | Purpose |
|---|---|---|
| `name` | **required** | Field name (`A-Z a-z 0-9 - _`) |
| `label` | `name` | Displayed label |
| `type` | `text` | `text`, `email`, `textarea`, `tel`, `url`, `select`, `checkbox` |
| `required` | `false` | Mandatory field |
| `max_length` | 200 (`textarea`: 5000, `email`: 254, `url`: 2048) | Maximum length |
| `placeholder` | — | Placeholder text |
| `options` | — | Choices of a `select` (required for that type) |

An unknown key is an error, so typos are caught at startup. The first `email`
field is used as `Reply-To`.

## Environment variables

| Variable | Default | Purpose |
|---|---|---|
| `SMTP_HOST` | **required** | SMTP server |
| `SMTP_SECURITY` | `starttls` | `starttls` (587), `tls` (465), `none` (local relay or tests only) |
| `SMTP_PORT` | depends on security | |
| `SMTP_USERNAME` / `SMTP_PASSWORD` | — | Credentials (`SMTP_PASSWORD_FILE` for a Docker secret) |
| `SMTP_FROM` | `SMTP_USERNAME` | Sender, e.g. `My site <site@example.com>` |
| `SMTP_TIMEOUT` | `15` | Timeout in seconds |
| `CONTACT_TO` | — | Default recipient(s), comma-separated |
| `CONTACT_ALLOWED_ORIGINS` | — | Default origins, comma-separated |
| `CONTACT_TRUST_PROXY` | `false` | Read the client IP from `X-Forwarded-For`. **Enable it behind a reverse proxy**, otherwise all visitors share one rate limit |
| `CONTACT_SECRET` | random | Token key, at least 32 characters (`CONTACT_SECRET_FILE` also works). Without it, tokens expire on restart |
| `CONTACT_FORMS` | `/etc/contact/forms.toml` | Configuration path |
| `CONTACT_LISTEN` | `0.0.0.0:8080` | Listen address |
| `CONTACT_BASE_PATH` | `/api/contact` | Route prefix |
| `CONTACT_MAX_BODY` | `16384` | Maximum submission size, in bytes |

## Commands

```
contact [serve]              start the service
contact check                check the configuration and the SMTP connection
contact render [FORM]        print a form's HTML
contact healthcheck          used by the Docker HEALTHCHECK
```

## API

| Route | Purpose |
|---|---|
| `POST /api/contact/<form>` | Submission (`application/x-www-form-urlencoded`). Answers with a 303 redirect, or JSON with `Accept: application/json`: `{"ok":true}` / `{"ok":false,"error":"…","field":"…"}` |
| `GET /api/contact/<form>/token` | Anti-spam token, `{"token":"…"}` |
| `GET /healthz` | `ok` |

Error codes: `unknown_form`, `forbidden_origin`, `rate_limited`,
`unsupported_content_type`, `missing_field`, `unknown_field`,
`duplicate_field`, `too_long`, `invalid_characters`, `invalid_email`,
`invalid_url`, `invalid_tel`, `invalid_choice`, `token_missing`,
`token_invalid`, `too_fast`, `token_expired`, `send_failed`.

## Security

- **Strict field allow-list**, with length limits and rejection of control
  and bidirectional characters. Line breaks are only accepted in a
  `textarea`, which rules out email header injection.
- **`Origin` header check** (falling back to `Referer`) against the allowed
  origins.
- **Honeypot**: an invisible field. If it is filled in, the service answers
  as if the submission succeeded, but sends nothing.
- **HMAC-SHA256 token** bound to the form, valid from `min_seconds` to
  `max_seconds` after the page was displayed. It is fetched by a small,
  optional script (under 1 KB).
- **In-memory per-IP rate limit.** IPv6 addresses are grouped by /64, and the
  table is bounded to withstand attacks.
- **Redirects only come from the configuration**, never from the request,
  and no client-supplied text is ever echoed back.
- **Hardened container**: `scratch`, non-root user, read-only file system, no
  Linux capabilities.

## Versions

The project follows [Semantic Versioning](https://semver.org/). Each release
publishes a `vX.Y.Z` git tag and images for amd64 and arm64:

| Image tag | Tracks |
|---|---|
| `X.Y.Z` | exactly that version |
| `X.Y` | patch releases of X.Y (**recommended**) |
| `X` | compatible releases of X (from 1.0 on) |
| `latest` | the latest release, breaking changes included |

The Hugo module is versioned with `hugo/vX.Y.Z` tags. Changes are listed on
the [releases page](https://github.com/victorprouff/contact/releases). Releases
are published with one click from GitHub Actions (see
[RELEASING.md](RELEASING.md)).

## Development

```bash
cargo test                  # unit and HTTP integration tests (fake SMTP, controlled clock)
tests/hugo_parity.sh        # the Hugo partial and `contact render` output the same HTML
tests/hugo_error.sh         # the contact-error shortcode shows the right message (Hugo + Node)
tests/e2e/run.sh            # Caddy + contact + Mailpit in Docker, full flows
KEEP=1 tests/e2e/run.sh     # keep it running: site on :8088, Mailpit on :8025
```

CI (GitHub Actions) runs all of the above on every pull request, against
Hugo 0.156 and the latest Hugo. The "CI OK" check must pass before merging.

Code layout (`src/`):

| Module | Role |
|---|---|
| `forms` | `forms.toml` model and validation |
| `settings` | environment reading (`Env` trait, testable) |
| `service` | the "receive a message" use case, independent of HTTP |
| `validate`, `token`, `ratelimit`, `origin` | anti-abuse rules, each on its own |
| `mail` | email composition and transport (`MailSender` trait) |
| `clock` | injectable time (`Clock` trait) |
| `http` | axum adapter: requests to the service, results to responses |
| `render` | HTML generation |

## License

Licensed under either of:

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE));
- MIT license ([LICENSE-MIT](LICENSE-MIT)),

at your option.

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in this project, as defined in the Apache-2.0
license, shall be dual licensed as above, without any additional terms or
conditions.
