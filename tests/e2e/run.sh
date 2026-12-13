#!/usr/bin/env bash
# Test de bout en bout : construit l'image et le site, démarre Caddy +
# contact + Mailpit, puis vérifie les parcours principaux avec curl.
# Prérequis : docker (compose), hugo >= 0.156, curl, python3.
# KEEP=1 laisse l'environnement démarré (site sur http://localhost:8088,
# Mailpit sur http://localhost:8025).
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
site="http://localhost:8088"
mailpit="http://localhost:8025"
compose=(docker compose -f "$here/compose.yml")

cleanup() {
  local status=$?
  if [ "$status" -ne 0 ]; then
    echo "--- journaux du service ---"
    "${compose[@]}" logs --no-color contact 2>/dev/null | tail -50 || true
  fi
  [ "${KEEP:-0}" = 1 ] || "${compose[@]}" down -v --remove-orphans >/dev/null 2>&1
}
trap cleanup EXIT

# La CI construit l'image elle-même, avec cache (CONTACT_E2E_SKIP_BUILD=1).
if [ -z "${CONTACT_E2E_SKIP_BUILD:-}" ]; then
  docker build -q -t contact:dev "$root" >/dev/null
fi
hugo --quiet --source "$here/site" --destination "$here/site/public" --cleanDestinationDir
"${compose[@]}" up -d --wait >/dev/null 2>&1 || "${compose[@]}" up -d
for _ in $(seq 30); do curl -fs "$site/contact/" >/dev/null && break; sleep 0.5; done
curl -fs -X DELETE "$mailpit/api/v1/messages" >/dev/null

failures=0
expect() {  # expect <description> <attendu> <obtenu>
  if [ "$2" == "$3" ]; then echo "ok   $1"; else echo "FAIL $1 : attendu « $2 », obtenu « $3 »"; failures=$((failures + 1)); fi
}
post() {  # post <form> <corps> [options curl…] → "code location"
  local form="$1" body="$2"; shift 2
  curl -s -o /dev/null -w '%{http_code} %{redirect_url}' -H "Origin: $site" \
    --data "$body" "$@" "$site/api/contact/$form"
}
count() { curl -fs "$mailpit/api/v1/messages" | python3 -c 'import json,sys; print(json.load(sys.stdin)["total"])'; }

valid="name=Ada&email=ada%40exemple.fr&message=Bonjour+depuis+le+test&website="

expect "la page de contact contient le formulaire" 1 "$(curl -fs "$site/contact/" | grep -c 'action="/api/contact/main"')"
expect "la page d'erreur contient le message détaillé" 1 "$(curl -fs "$site/erreur/" | grep -c '<p class="contact-error" data-contact-error>')"
expect "envoi sans JS → redirection /merci/" "303 $site/merci/" "$(post main "$valid")"
sleep 1
expect "un mail reçu" 1 "$(count)"
mail="$(curl -fs "$mailpit/api/v1/message/latest")"
expect "Reply-To = visiteur" ada@exemple.fr "$(python3 -c 'import json,sys; print(json.loads(sys.argv[1])["ReplyTo"][0]["Address"])' "$mail")"
expect "sujet" "Test e2e" "$(python3 -c 'import json,sys; print(json.loads(sys.argv[1])["Subject"])' "$mail")"

expect "email invalide → /erreur/" "303 $site/erreur/?error=invalid_email&field=email" \
  "$(post main "name=Ada&email=nope&message=x")"
expect "honeypot → faux succès" "303 $site/merci/" "$(post main "${valid/website=/website=spam}")"
expect "mauvaise origine → refus" "303 $site/erreur/?error=forbidden_origin" \
  "$(curl -s -o /dev/null -w '%{http_code} %{redirect_url}' -H 'Origin: https://evil.example' --data "$valid" "$site/api/contact/main")"
expect "jeton requis manquant" "303 $site/erreur/?error=token_missing" "$(post strict "$valid")"
token="$(curl -fs "$site/api/contact/strict/token" | python3 -c 'import json,sys; print(json.load(sys.stdin)["token"])')"
expect "jeton trop récent" "303 $site/erreur/?error=too_fast" "$(post strict "$valid&_token=$token")"
sleep 3
expect "jeton valide après 3 s" "303 $site/merci/" "$(post strict "$valid&_token=$token")"
expect "réponse JSON" '{"ok":true}' \
  "$(curl -s -H "Origin: $site" -H 'Accept: application/json' --data "$valid" "$site/api/contact/main")"
sleep 1
expect "trois mails au total" 3 "$(count)"
expect "6e envoi dans l'heure → 429" "303 $site/erreur/?error=rate_limited" \
  "$(for _ in 1 2 3; do post main "$valid" >/dev/null; done; post main "$valid")"
expect "conteneur en bonne santé" healthy "$(docker inspect -f '{{.State.Health.Status}}' contact-e2e-contact-1 2>/dev/null || echo starting)"
echo "mémoire : $(docker stats --no-stream --format '{{.MemUsage}}' contact-e2e-contact-1)"

if [ "$failures" -ne 0 ]; then
  echo "$failures échec(s)"
  exit 1
fi
echo "tous les tests e2e passent"
