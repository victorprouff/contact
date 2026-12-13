# contact

[English](README.md) · **Français**

Un petit service, écrit en Rust, qui ajoute un **formulaire de contact** à un
site statique (Hugo ou autre). Il reçoit le formulaire, le valide strictement
et vous l'envoie par mail **via votre compte SMTP existant**. Il fait une seule
chose, et il la fait bien.

- **Léger** : image Docker de 4 Mo (binaire statique dans `scratch`),
  moins de 1 Mo de RAM au repos.
- **Sans JavaScript obligatoire** : un `<form method="post">` classique avec
  une redirection vers votre page de remerciement.
- **Anti-spam sans service tiers** : champ piège (honeypot), jeton horodaté
  signé, limite d'envois par IP, vérification de l'origine.
- **Sans stockage** : aucune base de données. Rien n'est conservé ni
  journalisé, ni le contenu ni les IP.
- **Une seule source de vérité** : le fichier `forms.toml` décrit les
  formulaires. Le service s'en sert pour valider, et Hugo le lit pour générer
  le HTML.

## Comment ça marche

```
navigateur ──POST /api/contact/main──▶ reverse proxy ──▶ contact ──SMTP──▶ votre boîte mail
           ◀──303 → /merci/──────────
```

Le mail part de **votre** adresse, ce qui assure une bonne délivrabilité. Le
visiteur est placé en `Reply-To` : il suffit de cliquer sur « Répondre ».

## Installation

### 1. Décrire le formulaire : `data/forms.toml` dans le dépôt du site

```toml
[main]
subject = "Nouveau message depuis le site"
redirect = "/merci/"
error_redirect = "/erreur/"
```

C'est suffisant : sans `fields`, vous obtenez nom + email + message. Un
exemple complet (select, case à cocher, plusieurs formulaires) se trouve dans
[examples/forms.toml](examples/forms.toml).

Ce fichier ne contient **aucun secret**. Les destinataires (`to`) et les
origines autorisées (`allowed_origins`) peuvent rester dans l'environnement
(`CONTACT_TO`, `CONTACT_ALLOWED_ORIGINS`) si le dépôt est public.

### 2. Ajouter le service au `docker-compose.yml`

```yaml
contact:
  image: ghcr.io/victorprouff/contact:0.1   # voir « Versions »
  restart: unless-stopped
  env_file: .env.contact
  volumes:
    # Syntaxe longue : si le fichier manque, Compose s'arrête avec une erreur
    # au lieu de créer en silence un dossier vide à sa place.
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

Le chemin `source` est relatif au fichier `docker-compose.yml` : adaptez-le à
votre arborescence (`./data/forms.toml` si votre site Hugo est à la racine du
dépôt).

Les secrets SMTP vont dans `.env.contact` (voir
[examples/contact.env](examples/contact.env)). Un exemple complet avec Caddy :
[examples/docker-compose.yml](examples/docker-compose.yml).

### 3. Router `/api/contact/` vers le service

Avec Caddy :

```
handle /api/contact/* {
	reverse_proxy contact:8080
}
```

Pour nginx, voir [examples/nginx.conf](examples/nginx.conf). Comme le site et
l'API sont sur le même domaine, il n'y a pas de CORS à configurer.

### 4. Intégrer le formulaire au site

#### 4a. Installer le composant Hugo (choisir **une** option)

Nécessite Hugo 0.156 ou plus.

**Option 1 : module Hugo.** Il faut [Go](https://go.dev/dl/) et Git, sur
votre machine et là où le site est construit (l'image officielle
`ghcr.io/gohugoio/hugo` contient les deux). Votre site doit lui-même être un
module Hugo, c'est-à-dire avoir un fichier `go.mod` ; si ce n'est pas le cas,
initialisez-le une fois :

```bash
hugo mod init github.com/<vous>/<votre-site>
```

Ajoutez ensuite dans `hugo.toml` :

```toml
[module]
  [[module.imports]]
    path = "github.com/victorprouff/contact/hugo"
```

puis fixez une version :

```bash
hugo mod get github.com/victorprouff/contact/hugo@v0.1.0
```

Commitez `go.mod` et `go.sum`. Pour passer à une version plus récente, relancez
`hugo mod get` avec la nouvelle version.

> Sans `go.mod`, Hugo cherche le module dans `themes/` et échoue avec
> `module "github.com/victorprouff/contact/hugo" not found in ".../themes/..."`.
>
> `hugo mod init` écrit la version `go` du Go qui l'exécute. Cette ligne n'est
> qu'un minimum et votre site ne contient pas de code Go : si la machine qui
> construit le site a un Go plus ancien, baissez-la (par exemple `go 1.22`).

**Construire sans Go.** Si ce qui construit votre site n'a pas Go (une image
Docker de Hugo sans Go, un runner de CI…), le build échoue avec
`we found a go.mod file in your project, but you need to install Go to use it`.
« Vendorisez » alors le module une fois, sur une machine qui a Go :

```bash
hugo mod vendor
```

et commitez le dossier `_vendor/` créé. Hugo utilise ensuite cette copie : le
build n'a besoin ni de Go ni d'accès réseau. Relancez `hugo mod vendor` après
chaque `hugo mod get`.

**Option 2 : copier les fichiers.** Pas besoin de Go. Copiez le *contenu* du
dossier `hugo/` de ce dépôt dans `themes/contact/` de votre site (vous devez
obtenir `themes/contact/layouts/…`), puis ajoutez `contact` à `theme`, à côté
de votre thème actuel si vous en avez un :

```toml
theme = ["votre-theme", "contact"]
```

#### 4b. Insérer le formulaire (dans les deux cas)

Dans n'importe quelle page :

```markdown
{{< contact-form >}}            <!-- formulaire "main" -->
{{< contact-form "devis" >}}    <!-- un autre formulaire de forms.toml -->
```

Ou dans un template : `{{ partial "contact-form.html" (dict "id" "main") }}`.
Le chemin de l'API se change avec `params.contact.endpoint` (par défaut
`/api/contact`).

#### 4c. Créer les pages de résultat (dans les deux cas)

Créez les pages utilisées par `redirect` et `error_redirect`, par exemple
`content/merci.md` et `content/erreur.md`. La page d'erreur reçoit
`?error=<code>&field=<champ>`. Avec Hugo, placez-y le shortcode
`contact-error` pour afficher un message adapté à l'erreur :

```markdown
{{< contact-error >}}            <!-- erreurs du formulaire "main" -->
{{< contact-error "devis" >}}
```

Il affiche par exemple « Le champ « Email » est obligatoire », avec le `label`
du champ défini dans `forms.toml`. La page étant statique, c'est un petit
script qui choisit le message ; sans JavaScript, ou pour une erreur
inattendue, un message générique reste affiché. Rien de ce qui vient de l'URL
n'est affiché tel quel.

Chaque message peut être remplacé dans la configuration du site (`{field}` est
remplacé par le libellé du champ) :

```toml
[params.contact.messages]
_fallback = "Votre message n'est pas parti. Revenez en arrière et réessayez."
missing_field = "Merci de remplir le champ « {field} »."
rate_limited = "Vous avez envoyé beaucoup de messages : réessayez dans une heure."
```

Les clés possibles sont les codes d'erreur (voir « API »), plus `_fallback`
(message par défaut) et `_field` (libellé utilisé pour un champ inconnu).

#### Autre générateur ou HTML pur

Sautez 4a et 4b : le binaire affiche exactement le même HTML, à coller dans
votre page. Faites ensuite 4c.

```bash
docker run --rm --mount type=bind,src="$PWD/data/forms.toml",dst=/etc/contact/forms.toml,readonly ghcr.io/victorprouff/contact:0.1 render main
```

#### Apparence

Le formulaire a un style par défaut léger : centré, 36rem de large au plus,
champs sur toute la largeur, couleurs reprises du site (il fonctionne donc
avec un thème sombre). Toutes ses règles sont dans `:where()`, donc de
spécificité nulle : n'importe quelle règle de votre site l'emporte. Pour
l'ajuster, changez ses variables :

```css
.contact-form { --contact-accent: #e11d48; --contact-radius: 0; max-width: 48rem; }
```

Pour vous en passer, utilisez `contact render main --no-style`, ou avec Hugo :

```toml
[params.contact]
  style = false
```

Avec Hugo, vous pouvez aussi le remplacer par votre propre
`assets/contact-form.css`. Le balisage utilise des classes simples
(`contact-form`, `contact-field`, `contact-field-<nom>`, `contact-submit`).

## Référence de `forms.toml`

Chaque table de premier niveau définit un formulaire, nommé par son
identifiant (`a-z`, `0-9`, `-`, `_`).

| Clé | Défaut | Rôle |
|---|---|---|
| `to` | `CONTACT_TO` | Destinataire(s) : une chaîne ou une liste |
| `allowed_origins` | `CONTACT_ALLOWED_ORIGINS` | Origines autorisées (`https://exemple.fr`) |
| `subject` | `Nouveau message (<id>)` | Sujet du mail |
| `subject_field` | — | Champ ajouté au sujet |
| `redirect` | page minimale | Redirection après un envoi réussi |
| `error_redirect` | page minimale | Redirection en cas d'erreur (`?error=…&field=…`) |
| `token` | `optional` | `required` (JS obligatoire), `optional` (jeton vérifié s'il est présent), `off` |
| `min_seconds` / `max_seconds` | `3` / `86400` | Âge accepté pour le jeton |
| `rate_limit` | `5` | Envois max par IP et par heure |
| `honeypot` | `website` | Nom du champ piège |
| `submit_label` | `Envoyer` | Texte du bouton |
| `fields` | nom, email, message | Liste des champs (voir ci-dessous) |

Pour chaque champ (`[[<id>.fields]]`) :

| Clé | Défaut | Rôle |
|---|---|---|
| `name` | **obligatoire** | Nom du champ (`A-Z a-z 0-9 - _`) |
| `label` | `name` | Libellé affiché |
| `type` | `text` | `text`, `email`, `textarea`, `tel`, `url`, `select`, `checkbox` |
| `required` | `false` | Champ obligatoire |
| `max_length` | 200 (`textarea` : 5000, `email` : 254, `url` : 2048) | Longueur maximale |
| `placeholder` | — | Texte indicatif |
| `options` | — | Choix possibles d'un `select` (obligatoire pour ce type) |

Une clé inconnue est une erreur, ce qui attrape les fautes de frappe dès le
démarrage. Le premier champ `email` sert de `Reply-To`.

## Variables d'environnement

| Variable | Défaut | Rôle |
|---|---|---|
| `SMTP_HOST` | **obligatoire** | Serveur SMTP |
| `SMTP_SECURITY` | `starttls` | `starttls` (587), `tls` (465), `none` (relais local ou tests uniquement) |
| `SMTP_PORT` | selon la sécurité | |
| `SMTP_USERNAME` / `SMTP_PASSWORD` | — | Identifiants (`SMTP_PASSWORD_FILE` pour un secret Docker) |
| `SMTP_FROM` | `SMTP_USERNAME` | Expéditeur, ex. `Mon site <site@exemple.fr>` |
| `SMTP_TIMEOUT` | `15` | Délai max en secondes |
| `CONTACT_TO` | — | Destinataire(s) par défaut, séparés par des virgules |
| `CONTACT_ALLOWED_ORIGINS` | — | Origines par défaut, séparées par des virgules |
| `CONTACT_TRUST_PROXY` | `false` | Lire l'IP client dans `X-Forwarded-For`. **À activer derrière un reverse proxy**, sinon tous les visiteurs partagent la même limite |
| `CONTACT_SECRET` | aléatoire | Clé des jetons, 32 caractères min. (`CONTACT_SECRET_FILE` possible). Sans elle, les jetons expirent au redémarrage |
| `CONTACT_FORMS` | `/etc/contact/forms.toml` | Chemin de la configuration |
| `CONTACT_LISTEN` | `0.0.0.0:8080` | Adresse d'écoute |
| `CONTACT_BASE_PATH` | `/api/contact` | Préfixe des routes |
| `CONTACT_MAX_BODY` | `16384` | Taille max d'un envoi, en octets |

## Commandes

```
contact [serve]              démarre le service
contact check                vérifie la configuration et la connexion SMTP
contact render [FORM]        affiche le HTML d'un formulaire
contact healthcheck          utilisé par le HEALTHCHECK Docker
```

## API

| Route | Rôle |
|---|---|
| `POST /api/contact/<form>` | Envoi (`application/x-www-form-urlencoded`). Répond par une redirection 303, ou en JSON avec `Accept: application/json` : `{"ok":true}` / `{"ok":false,"error":"…","field":"…"}` |
| `GET /api/contact/<form>/token` | Jeton anti-spam, `{"token":"…"}` |
| `GET /healthz` | `ok` |

Codes d'erreur : `unknown_form`, `forbidden_origin`, `rate_limited`,
`unsupported_content_type`, `missing_field`, `unknown_field`,
`duplicate_field`, `too_long`, `invalid_characters`, `invalid_email`,
`invalid_url`, `invalid_tel`, `invalid_choice`, `token_missing`,
`token_invalid`, `too_fast`, `token_expired`, `send_failed`.

## Sécurité

- **Liste blanche stricte des champs**, avec limites de longueur et refus des
  caractères de contrôle et des caractères bidirectionnels. Les retours à la
  ligne ne sont acceptés que dans un `textarea`, ce qui empêche toute
  injection d'en-têtes mail.
- **Vérification de l'en-tête `Origin`** (à défaut `Referer`) contre les
  origines autorisées.
- **Champ piège** : un champ invisible. S'il est rempli, le service répond
  comme si l'envoi avait réussi, mais n'envoie rien.
- **Jeton HMAC-SHA256** lié au formulaire, valable de `min_seconds` à
  `max_seconds` après l'affichage. Il est récupéré par un petit script
  facultatif (moins de 1 Ko).
- **Limite d'envois par IP en mémoire.** Les IPv6 sont regroupées par /64, et
  la table est bornée pour résister aux attaques.
- **Les redirections ne viennent que de la configuration**, jamais de la
  requête, et aucun texte fourni par le client n'est renvoyé.
- **Conteneur durci** : `scratch`, utilisateur non-root, système de fichiers
  en lecture seule, aucune capacité Linux.

## Versions

Le projet suit le [versionnage sémantique](https://semver.org/lang/fr/). Chaque
version publie un tag git `vX.Y.Z` et des images pour amd64 et arm64 :

| Tag d'image | Suit |
|---|---|
| `X.Y.Z` | exactement cette version |
| `X.Y` | les correctifs de X.Y (**recommandé**) |
| `X` | les versions compatibles de X (à partir de 1.0) |
| `latest` | la dernière version, y compris les changements incompatibles |

Le module Hugo est versionné avec des tags `hugo/vX.Y.Z`. Les changements sont
listés sur la [page des releases](https://github.com/victorprouff/contact/releases).
Une release se publie en un clic depuis GitHub Actions (voir
[RELEASING.md](RELEASING.md), en anglais).

## Développement

```bash
cargo test                  # tests unitaires et d'intégration HTTP (faux SMTP, horloge contrôlée)
tests/hugo_parity.sh        # le partial Hugo et `contact render` produisent le même HTML
tests/hugo_error.sh         # le shortcode contact-error affiche le bon message (Hugo + Node)
tests/e2e/run.sh            # Caddy + contact + Mailpit dans Docker, parcours complets
KEEP=1 tests/e2e/run.sh     # laisse tourner : site sur :8088, Mailpit sur :8025
```

La CI (GitHub Actions) lance tout cela sur chaque pull request, avec Hugo
0.156 et la dernière version de Hugo. Le check « CI OK » doit passer avant
toute fusion.

Organisation du code (`src/`) :

| Module | Rôle |
|---|---|
| `forms` | modèle et validation de `forms.toml` |
| `settings` | lecture de l'environnement (trait `Env`, testable) |
| `service` | cas d'usage « recevoir un message », indépendant du HTTP |
| `validate`, `token`, `ratelimit`, `origin` | règles anti-abus, chacune isolée |
| `mail` | composition du mail et transport (trait `MailSender`) |
| `clock` | temps injectable (trait `Clock`) |
| `http` | adaptation axum : requêtes vers le service, résultats vers les réponses |
| `render` | génération du HTML |

## Licence

Au choix :

- licence Apache, version 2.0 ([LICENSE-APACHE](LICENSE-APACHE)) ;
- licence MIT ([LICENSE-MIT](LICENSE-MIT)).

Sauf mention contraire explicite, toute contribution soumise pour inclusion
dans ce projet, au sens de la licence Apache-2.0, est placée sous cette même
double licence, sans condition supplémentaire.
