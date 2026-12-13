#!/usr/bin/env bash
# Vérifie que le partial Hugo et `contact render` produisent le même HTML
# (à l'espacement près) pour chaque formulaire de examples/forms.toml, et
# pour le formulaire par défaut (sans data/forms.toml).
# Prérequis : hugo >= 0.156, cargo, python3.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
# Sous target/ plutôt que /tmp : hugo installé en snap a son propre /tmp.
work="$root/target/hugo-parity"
rm -rf "$work" && mkdir -p "$work"


cargo build --quiet --manifest-path "$root/Cargo.toml"
bin="$root/target/debug/contact"

normalize() {
  python3 -c '
import re, sys
html = sys.stdin.read()
start = html.find("<style>") if "<style>" in html else html.index("<form")
end = html.index("</script>") + len("</script>")
html = re.sub(r">\s+<", "><", html[start:end])
print(re.sub(r"\s+", " ", html).strip())'
}

check() {  # check <nom du cas> <fichier forms.toml ou vide> <ids…>
  local name="$1" forms="$2"; shift 2
  local site="$work/$name"
  mkdir -p "$site/content" "$site/data" "$site/layouts"
  echo '{{ .Content }}' > "$site/layouts/page.html"
  printf 'baseURL = "https://exemple.fr/"\ntheme = "hugo"\nthemesDir = "%s"\n' "$root" > "$site/hugo.toml"
  [ -n "$forms" ] && cp "$forms" "$site/data/forms.toml"
  for id in "$@"; do
    printf -- '---\ntitle: %s\n---\n{{< contact-form "%s" >}}\n' "$id" "$id" > "$site/content/$id.md"
  done
  hugo --quiet --source "$site" --destination "$site/public"
  local status=0
  for id in "$@"; do
    if [ -n "$forms" ]; then
      expected="$(CONTACT_FORMS="$forms" "$bin" render "$id" | normalize)"
    else
      expected="$(env -u CONTACT_FORMS "$bin" render "$id" | normalize)"
    fi
    actual="$(normalize < "$site/public/$id/index.html")"
    if [ "$expected" == "$actual" ]; then
      echo "ok   $name/$id"
    else
      echo "DIFF $name/$id"
      diff <(echo "${expected//></>$'\n'<}") <(echo "${actual//></>$'\n'<}") || true
      status=1
    fi
  done
  return $status
}

check exemple "$root/examples/forms.toml" main devis
check defaut "" main
