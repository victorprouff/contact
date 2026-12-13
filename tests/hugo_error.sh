#!/usr/bin/env bash
# Vérifie le shortcode contact-error : Hugo génère la page, puis Node
# exécute le script produit avec différentes URL d'erreur.
# Prérequis : hugo >= 0.156, node.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
# Sous target/ plutôt que /tmp : hugo installé en snap a son propre /tmp.
site="$root/target/hugo-error"
rm -rf "$site" && mkdir -p "$site/content" "$site/data" "$site/layouts"

cat > "$site/hugo.toml" <<TOML
baseURL = "https://exemple.fr/"
theme = "hugo"
themesDir = "$root"
[params.contact.messages]
rate_limited = "Doucement !"
_field = "ce champ-là"
TOML
cat > "$site/data/forms.toml" <<'TOML'
[main]
[[main.fields]]
name = "email"
label = "Votre adresse"
type = "email"
TOML
echo '{{ .Content }}' > "$site/layouts/page.html"
printf -- '---\ntitle: Erreur\n---\n{{< contact-error >}}\n' > "$site/content/erreur.md"
hugo --quiet --source "$site" --destination "$site/public"

fallback="Le message n'a pas pu être envoyé. Revenez à la page précédente pour réessayer."
cat > "$site/cases.json" <<JSON
[
  { "search": "", "expected": "$fallback" },
  { "search": "?error=missing_field&field=email",
    "expected": "Le champ « Votre adresse » est obligatoire. Revenez à la page précédente pour le remplir." },
  { "search": "?error=too_long&field=%3Cimg%20src%3Dx%3E",
    "expected": "Le champ « ce champ-là » est trop long. Revenez à la page précédente pour le raccourcir." },
  { "search": "?error=invalid_email&field=email",
    "expected": "L'adresse email n'est pas valide. Revenez à la page précédente pour la corriger." },
  { "search": "?error=rate_limited", "expected": "Doucement !" },
  { "search": "?error=send_failed", "expected": "Un problème technique a empêché l'envoi. Réessayez plus tard." },
  { "search": "?error=forbidden_origin", "expected": "$fallback" },
  { "search": "?error=_field", "expected": "$fallback" },
  { "search": "?error=__proto__", "expected": "$fallback" },
  { "search": "?error=toString", "expected": "$fallback" }
]
JSON
node "$root/tests/hugo_error.mjs" "$site/public/erreur/index.html" "$site/cases.json"
