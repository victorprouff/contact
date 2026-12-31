//! Définition des formulaires (`forms.toml`).
//!
//! Ce fichier ne contient aucun secret : il est pensé pour être partagé avec
//! le site statique (Hugo le lit depuis `data/forms.toml` pour générer le
//! HTML). Les destinataires et origines peuvent venir de l'environnement
//! (voir [`FormDefaults`]) pour ne pas exposer d'adresse dans un dépôt public.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use lettre::message::Mailbox;
use serde::Deserialize;

/// Nom du champ caché qui transporte le jeton anti-spam.
pub const TOKEN_FIELD: &str = "_token";
pub const DEFAULT_FORM_ID: &str = "main";

const MAX_FIELDS: usize = 50;
const MAX_FIELD_LENGTH: usize = 100_000;

pub type Forms = BTreeMap<String, Form>;

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum FieldType {
    #[default]
    Text,
    Email,
    Textarea,
    Tel,
    Url,
    Select,
    Checkbox,
}

impl FieldType {
    fn default_max_length(self) -> usize {
        match self {
            FieldType::Textarea => 5000,
            FieldType::Email => 254,
            FieldType::Url => 2048,
            _ => 200,
        }
    }

    pub fn is_multiline(self) -> bool {
        self == FieldType::Textarea
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub name: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(rename = "type", default)]
    pub kind: FieldType,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub max_length: Option<usize>,
    #[serde(default)]
    pub placeholder: Option<String>,
    #[serde(default)]
    pub options: Vec<String>,
}

impl Field {
    fn required(name: &str, label: &str, kind: FieldType) -> Self {
        Field {
            name: name.into(),
            label: Some(label.into()),
            kind,
            required: true,
            max_length: None,
            placeholder: None,
            options: Vec::new(),
        }
    }

    pub fn label(&self) -> &str {
        self.label.as_deref().unwrap_or(&self.name)
    }

    pub fn max_length(&self) -> usize {
        self.max_length.unwrap_or(self.kind.default_max_length())
    }
}

/// Champs du formulaire par défaut : nom, email, message.
pub fn default_fields() -> Vec<Field> {
    vec![
        Field::required("name", "Nom", FieldType::Text),
        Field::required("email", "Email", FieldType::Email),
        Field::required("message", "Message", FieldType::Textarea),
    ]
}

/// Traitement du jeton horodaté signé.
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum TokenPolicy {
    /// Jeton obligatoire : le formulaire exige JavaScript.
    Required,
    /// Jeton vérifié s'il est présent ; sans JS, honeypot + limite par IP.
    #[default]
    Optional,
    /// Jeton ignoré.
    Off,
}

/// Accepte `"a"` comme `["a", "b"]` dans le TOML.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum OneOrMany {
    One(String),
    Many(Vec<String>),
}

impl From<OneOrMany> for Vec<String> {
    fn from(v: OneOrMany) -> Self {
        match v {
            OneOrMany::One(s) => vec![s],
            OneOrMany::Many(v) => v,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Form {
    #[serde(default)]
    to: Option<OneOrMany>,
    #[serde(default)]
    allowed_origins: Option<OneOrMany>,
    #[serde(default)]
    pub subject: Option<String>,
    /// Champ dont la valeur est ajoutée au sujet du mail.
    #[serde(default)]
    pub subject_field: Option<String>,
    /// Confirmation subject sent as an email back to visitor
    pub confirm_subject: Option<String>,
    /// Confirmation message sent as an email back to visitor
    pub confirm_body: Option<String>,
    /// Page vers laquelle rediriger après un envoi réussi.
    #[serde(default)]
    pub redirect: Option<String>,
    /// Page vers laquelle rediriger en cas d'erreur (`?error=<code>` ajouté).
    #[serde(default)]
    pub error_redirect: Option<String>,
    #[serde(default = "default_honeypot")]
    pub honeypot: String,
    #[serde(default)]
    pub token: TokenPolicy,
    #[serde(default = "default_min_seconds")]
    pub min_seconds: u64,
    #[serde(default = "default_max_seconds")]
    pub max_seconds: u64,
    /// Nombre maximal d'envois par IP et par heure.
    #[serde(default = "default_rate_limit")]
    pub rate_limit: u32,
    /// Texte du bouton (rendu HTML).
    #[serde(default)]
    pub submit_label: Option<String>,
    #[serde(default)]
    fields: Option<Vec<Field>>,

    /// Destinataires résolus (mode [`Mode::Serve`]).
    #[serde(skip)]
    pub recipients: Vec<Mailbox>,
    /// Origines résolues et normalisées (mode [`Mode::Serve`]).
    #[serde(skip)]
    pub origins: Vec<String>,
}

fn default_honeypot() -> String {
    "website".into()
}
fn default_min_seconds() -> u64 {
    3
}
fn default_max_seconds() -> u64 {
    24 * 3600
}
fn default_rate_limit() -> u32 {
    5
}

impl Default for Form {
    fn default() -> Self {
        toml::from_str("").expect("un formulaire vide est valide")
    }
}

impl Form {
    pub fn fields(&self) -> &[Field] {
        self.fields.as_deref().unwrap_or_default()
    }
}

/// Valeurs de repli pour `to` et `allowed_origins`.
#[derive(Debug, Default, Clone)]
pub struct FormDefaults {
    pub to: Vec<String>,
    pub allowed_origins: Vec<String>,
}

/// `Serve` exige destinataires et origines ; `Render` n'en a pas besoin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Serve,
    Render,
}

/// Charge `forms.toml`. Si le fichier n'existe pas et que son chemin n'a pas
/// été donné explicitement, on utilise le formulaire par défaut `main`.
pub fn load(path: &Path, explicit: bool, defaults: &FormDefaults, mode: Mode) -> Result<Forms, String> {
    if path.is_dir() {
        return Err(directory_error(path));
    }
    let forms = match std::fs::read_to_string(path) {
        Ok(text) => parse(&text).map_err(|e| format!("{} : {e}", path.display()))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !explicit => {
            Forms::from([(DEFAULT_FORM_ID.to_string(), Form::default())])
        }
        Err(e) => return Err(format!("lecture de {} : {e}", path.display())),
    };
    resolve(forms, defaults, mode)
}

/// Docker crée un dossier vide quand le fichier source d'un montage n'existe
/// pas sur l'hôte : on l'explique plutôt que d'afficher « Is a directory ».
fn directory_error(path: &Path) -> String {
    format!(
        "{} est un dossier, pas un fichier. C'est ce qui arrive quand le fichier monté \
         n'existe pas sur l'hôte : Docker crée alors un dossier vide à sa place. \
         Vérifiez le chemin source du volume (relatif au docker-compose.yml), \
         supprimez le dossier vide créé sur l'hôte, puis relancez.",
        path.display()
    )
}

pub fn parse(text: &str) -> Result<Forms, String> {
    toml::from_str(text).map_err(|e| e.to_string())
}

/// Complète (champs par défaut, valeurs de repli) et vérifie chaque formulaire.
pub fn resolve(mut forms: Forms, defaults: &FormDefaults, mode: Mode) -> Result<Forms, String> {
    if forms.is_empty() {
        return Err("aucun formulaire défini".into());
    }
    for (id, form) in forms.iter_mut() {
        resolve_one(id, form, defaults, mode).map_err(|e| format!("formulaire « {id} » : {e}"))?;
    }
    Ok(forms)
}

fn resolve_one(id: &str, form: &mut Form, defaults: &FormDefaults, mode: Mode) -> Result<(), String> {
    check_form_id(id)?;
    if form.fields.as_ref().is_none_or(Vec::is_empty) {
        form.fields = Some(default_fields());
    }
    check_fields(form)?;
    check_options(form)?;
    if mode == Mode::Serve {
        form.recipients = resolve_recipients(form, defaults)?;
        form.origins = resolve_origins(form, defaults)?;
    }
    Ok(())
}

fn check_form_id(id: &str) -> Result<(), String> {
    let valid = !id.is_empty()
        && id.len() <= 64
        && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
    if valid { Ok(()) } else { Err("identifiant invalide (a-z, 0-9, - et _ uniquement)".into()) }
}

fn check_fields(form: &Form) -> Result<(), String> {
    let fields = form.fields();
    if fields.len() > MAX_FIELDS {
        return Err(format!("{MAX_FIELDS} champs maximum"));
    }
    if !valid_name(&form.honeypot) {
        return Err(format!("nom de honeypot invalide : {}", form.honeypot));
    }
    let mut names = HashSet::new();
    for f in fields {
        if !valid_name(&f.name) || f.name.starts_with('_') {
            return Err(format!("nom de champ invalide : « {} » (A-Z, a-z, 0-9, - et _, sans _ initial)", f.name));
        }
        if f.name == form.honeypot {
            return Err(format!("le champ « {} » porte le même nom que le honeypot", f.name));
        }
        if !names.insert(f.name.as_str()) {
            return Err(format!("champ en double : {}", f.name));
        }
        if !(1..=MAX_FIELD_LENGTH).contains(&f.max_length()) {
            return Err(format!("max_length hors limites pour « {} »", f.name));
        }
        if f.kind == FieldType::Select && f.options.is_empty() {
            return Err(format!("le champ select « {} » n'a pas d'options", f.name));
        }
    }
    Ok(())
}

fn check_options(form: &Form) -> Result<(), String> {
    if let Some(sf) = &form.subject_field {
        match form.fields().iter().find(|f| &f.name == sf) {
            None => return Err(format!("subject_field « {sf} » ne correspond à aucun champ")),
            Some(f) if f.kind.is_multiline() => return Err("subject_field ne peut pas être un textarea".into()),
            Some(_) => {}
        }
    }
    if form.min_seconds >= form.max_seconds {
        return Err("min_seconds doit être inférieur à max_seconds".into());
    }
    if form.rate_limit == 0 {
        return Err("rate_limit doit être au moins 1".into());
    }
    for url in [&form.redirect, &form.error_redirect].into_iter().flatten() {
        let allowed_start = url.starts_with('/') || url.starts_with("https://") || url.starts_with("http://");
        if !allowed_start || url.chars().any(char::is_control) {
            return Err(format!("URL de redirection invalide : {url}"));
        }
    }
    Ok(())
}

fn resolve_recipients(form: &Form, defaults: &FormDefaults) -> Result<Vec<Mailbox>, String> {
    let to: Vec<String> = form.to.clone().map_or_else(|| defaults.to.clone(), Into::into);
    if to.is_empty() {
        return Err("aucun destinataire (clé `to` ou variable CONTACT_TO)".into());
    }
    to.iter().map(|t| t.parse::<Mailbox>().map_err(|e| format!("destinataire invalide « {t} » : {e}"))).collect()
}

fn resolve_origins(form: &Form, defaults: &FormDefaults) -> Result<Vec<String>, String> {
    let origins: Vec<String> =
        form.allowed_origins.clone().map_or_else(|| defaults.allowed_origins.clone(), Into::into);
    if origins.is_empty() {
        return Err("aucune origine autorisée (clé `allowed_origins` ou variable CONTACT_ALLOWED_ORIGINS)".into());
    }
    origins.iter().map(|o| normalize_origin(o)).collect()
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 64 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// `https://Exemple.fr/` → `https://exemple.fr`. Refuse les chemins.
fn normalize_origin(o: &str) -> Result<String, String> {
    let o = o.trim().trim_end_matches('/').to_ascii_lowercase();
    let host = o
        .strip_prefix("https://")
        .or_else(|| o.strip_prefix("http://"))
        .ok_or_else(|| format!("origine invalide « {o} » : doit commencer par https:// ou http://"))?;
    if host.is_empty() || host.contains(['/', '?', '#', ' ']) {
        return Err(format!("origine invalide « {o} » : schéma + domaine uniquement, sans chemin"));
    }
    Ok(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defaults() -> FormDefaults {
        FormDefaults { to: vec!["moi@exemple.fr".into()], allowed_origins: vec!["https://Exemple.fr/".into()] }
    }

    #[test]
    fn empty_form_gets_default_fields_and_fallbacks() {
        let forms = resolve(parse("[main]").unwrap(), &defaults(), Mode::Serve).unwrap();
        let f = &forms["main"];
        let names: Vec<_> = f.fields().iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["name", "email", "message"]);
        assert_eq!(f.origins, ["https://exemple.fr"]);
        assert_eq!(f.recipients.len(), 1);
        assert_eq!(f.token, TokenPolicy::Optional);
        assert_eq!(f.honeypot, "website");
    }

    #[test]
    fn full_form_overrides_defaults() {
        let text = r#"
            [devis]
            to = ["a@exemple.fr", "Bob <b@exemple.fr>"]
            allowed_origins = "https://autre.fr"
            subject = "Demande de devis"
            subject_field = "sujet"
            redirect = "/merci/"
            token = "required"

            [[devis.fields]]
            name = "sujet"
            required = true

            [[devis.fields]]
            name = "budget"
            type = "select"
            options = ["< 1k", "1k-5k"]
        "#;
        let forms = resolve(parse(text).unwrap(), &defaults(), Mode::Serve).unwrap();
        let f = &forms["devis"];
        assert_eq!(f.recipients.len(), 2);
        assert_eq!(f.origins, ["https://autre.fr"]);
        assert_eq!(f.token, TokenPolicy::Required);
        assert_eq!(f.fields()[1].kind, FieldType::Select);
        assert_eq!(f.fields()[0].max_length(), 200);
    }

    #[test]
    fn rejects_invalid_configs() {
        let cases = [
            ("[main]\nunknown_key = 1", "clé inconnue (faute de frappe)"),
            ("[Main]", "id en majuscules"),
            ("[main]\n[[main.fields]]\nname = \"_x\"", "nom réservé"),
            ("[main]\n[[main.fields]]\nname = \"a b\"", "nom avec espace"),
            ("[main]\n[[main.fields]]\nname = \"website\"", "collision honeypot"),
            ("[main]\n[[main.fields]]\nname = \"a\"\n[[main.fields]]\nname = \"a\"", "doublon"),
            ("[main]\n[[main.fields]]\nname = \"a\"\ntype = \"select\"", "select sans options"),
            ("[main]\n[[main.fields]]\nname = \"a\"\nmax_length = 0", "max_length nul"),
            ("[main]\n[[main.fields]]\nname = \"a\"\ntype = \"date\"", "type inconnu"),
            ("[main]\nsubject_field = \"nope\"", "subject_field inconnu"),
            ("[main]\nsubject_field = \"message\"", "subject_field textarea"),
            ("[main]\nmin_seconds = 10\nmax_seconds = 5", "fenêtre de jeton inversée"),
            ("[main]\nrate_limit = 0", "rate_limit nul"),
            ("[main]\nallowed_origins = \"https://exemple.fr/contact\"", "origine avec chemin"),
            ("[main]\nallowed_origins = \"exemple.fr\"", "origine sans schéma"),
            ("[main]\nto = \"pas-une-adresse\"", "destinataire invalide"),
            ("[main]\nredirect = \"javascript:alert(1)\"", "redirection dangereuse"),
            ("", "aucun formulaire"),
        ];
        for (text, why) in cases {
            let res = parse(text).and_then(|f| resolve(f, &defaults(), Mode::Serve));
            assert!(res.is_err(), "devrait échouer : {why}");
        }
    }

    #[test]
    fn serve_requires_recipient_and_origin_but_render_does_not() {
        let forms = parse("[main]").unwrap();
        assert!(resolve(forms.clone(), &FormDefaults::default(), Mode::Serve).is_err());
        assert!(resolve(forms, &FormDefaults::default(), Mode::Render).is_ok());
    }

    #[test]
    fn missing_file_falls_back_to_default_form_unless_explicit() {
        let path = Path::new("/nonexistent/forms.toml");
        let forms = load(path, false, &defaults(), Mode::Serve).unwrap();
        assert!(forms.contains_key(DEFAULT_FORM_ID));
        assert!(load(path, true, &defaults(), Mode::Serve).is_err());
    }

    #[test]
    fn directory_instead_of_file_is_explained() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        for explicit in [false, true] {
            let err = load(&dir, explicit, &defaults(), Mode::Serve).unwrap_err();
            assert!(err.contains("est un dossier"), "{err}");
            assert!(err.contains("docker-compose.yml"), "{err}");
        }
    }
}
