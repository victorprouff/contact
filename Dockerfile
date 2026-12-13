# syntax=docker/dockerfile:1

# --- Build : binaire statique (musl) ---------------------------------------
FROM rust:1-alpine AS build
RUN apk add --no-cache musl-dev
WORKDIR /src

# Dépendances d'abord, pour profiter du cache Docker.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo "fn main() {}" > src/main.rs && touch src/lib.rs \
    && cargo build --release --locked \
    && rm -rf src

COPY src ./src
# Style par défaut, partagé avec le module Hugo (include_str! dans render.rs).
COPY hugo/assets/contact-form.css ./hugo/assets/
# Version affichée par `contact --version`, fournie par le workflow de release.
ARG VERSION=dev
RUN touch src/main.rs src/lib.rs && CONTACT_VERSION="$VERSION" cargo build --release --locked

# --- Image finale : le binaire seul ----------------------------------------
FROM scratch
ARG VERSION=dev
LABEL org.opencontainers.image.version="$VERSION"
COPY --from=build /src/target/release/contact /contact
USER 65534:65534
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s CMD ["/contact", "healthcheck"]
ENTRYPOINT ["/contact"]
