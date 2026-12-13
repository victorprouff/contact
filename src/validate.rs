//! Validation stricte d'un envoi : liste blanche des champs, types, longueurs,
//! caractères de contrôle. Tout ce qui n'est pas prévu est refusé.

use std::collections::HashSet;

use lettre::Address;
use lettre::message::Mailbox;

use crate::forms::{Field, FieldType, Form, TOKEN_FIELD};

#[derive(Debug)]
pub struct Entry {
    pub label: String,
    pub value: String,
    pub multiline: bool,
}

#[derive(Debug)]
pub struct Submission {
    pub entries: Vec<Entry>,
    /// Premier champ email : utilisé en `Reply-To`.
    pub reply_to: Option<Mailbox>,
    pub subject_extra: Option<String>,
    pub token: Option<String>,
}

/// Raison du refus d'une valeur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputError {
    DuplicateField,
    UnknownField,
    MissingField,
    TooLong,
    InvalidCharacters,
    InvalidEmail,
    InvalidUrl,
    InvalidTel,
    InvalidChoice,
}

impl InputError {
    pub fn code(self) -> &'static str {
        match self {
            InputError::DuplicateField => "duplicate_field",
            InputError::UnknownField => "unknown_field",
            InputError::MissingField => "missing_field",
            InputError::TooLong => "too_long",
            InputError::InvalidCharacters => "invalid_characters",
            InputError::InvalidEmail => "invalid_email",
            InputError::InvalidUrl => "invalid_url",
            InputError::InvalidTel => "invalid_tel",
            InputError::InvalidChoice => "invalid_choice",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Rejection {
    /// Honeypot rempli : on fait semblant d'accepter, sans rien envoyer.
    Spam,
    /// `field` n'est renseigné que pour un champ défini dans la
    /// configuration : un nom inventé par le client n'est jamais renvoyé.
    Invalid { error: InputError, field: Option<String> },
}

fn invalid(error: InputError, field: &str) -> Rejection {
    Rejection::Invalid { error, field: Some(field.to_string()) }
}

/// Valide un envoi brut (paires clé/valeur décodées) contre la définition
/// du formulaire.
pub fn validate(form: &Form, pairs: &[(String, String)]) -> Result<Submission, Rejection> {
    if honeypot_filled(form, pairs) {
        return Err(Rejection::Spam);
    }
    check_keys(form, pairs)?;
    let get = |name: &str| pairs.iter().find(|(k, _)| k == name).map(|(_, v)| v.trim());

    let mut sub = Submission {
        entries: Vec::with_capacity(form.fields().len()),
        reply_to: None,
        subject_extra: None,
        token: get(TOKEN_FIELD).filter(|t| !t.is_empty()).map(str::to_string),
    };
    for field in form.fields() {
        let Some(value) =
            clean_value(field, get(&field.name).unwrap_or("")).map_err(|error| invalid(error, &field.name))?
        else {
            continue;
        };
        if field.kind == FieldType::Email && sub.reply_to.is_none() {
            // `clean_value` a déjà validé l'adresse.
            sub.reply_to = value.parse::<Address>().ok().map(|a| Mailbox::new(None, a));
        }
        if form.subject_field.as_deref() == Some(field.name.as_str()) {
            sub.subject_extra = Some(value.chars().take(MAX_SUBJECT_EXTRA).collect());
        }
        sub.entries.push(Entry { label: field.label().to_string(), value, multiline: field.kind.is_multiline() });
    }
    Ok(sub)
}

const MAX_SUBJECT_EXTRA: usize = 120;

fn honeypot_filled(form: &Form, pairs: &[(String, String)]) -> bool {
    pairs.iter().any(|(k, v)| *k == form.honeypot && !v.trim().is_empty())
}

/// Liste blanche : chaque clé doit être un champ connu, une seule fois.
fn check_keys(form: &Form, pairs: &[(String, String)]) -> Result<(), Rejection> {
    let mut seen = HashSet::new();
    for (name, _) in pairs {
        let known = *name == form.honeypot || name == TOKEN_FIELD || form.fields().iter().any(|f| f.name == *name);
        if !known {
            return Err(Rejection::Invalid { error: InputError::UnknownField, field: None });
        }
        if !seen.insert(name.as_str()) {
            return Err(invalid(InputError::DuplicateField, name));
        }
    }
    Ok(())
}

/// Valeur nettoyée d'un champ, `None` si un champ facultatif est vide.
fn clean_value(field: &Field, raw: &str) -> Result<Option<String>, InputError> {
    if field.kind == FieldType::Checkbox {
        let checked = !raw.is_empty();
        if field.required && !checked {
            return Err(InputError::MissingField);
        }
        return Ok(Some(if checked { "oui" } else { "non" }.into()));
    }
    if raw.is_empty() {
        return if field.required { Err(InputError::MissingField) } else { Ok(None) };
    }
    let multiline = field.kind.is_multiline();
    let value = if multiline { raw.replace("\r\n", "\n").replace('\r', "\n") } else { raw.to_string() };
    if value.chars().count() > field.max_length() {
        return Err(InputError::TooLong);
    }
    if value.chars().any(|c| forbidden_char(c, multiline)) {
        return Err(InputError::InvalidCharacters);
    }
    check_kind(field, &value)?;
    Ok(Some(value))
}

/// Contrôle propre au type du champ.
fn check_kind(field: &Field, value: &str) -> Result<(), InputError> {
    match field.kind {
        FieldType::Email => value.parse::<Address>().map(|_| ()).map_err(|_| InputError::InvalidEmail),
        FieldType::Url => ensure(
            (value.starts_with("https://") || value.starts_with("http://")) && !value.contains(char::is_whitespace),
            InputError::InvalidUrl,
        ),
        FieldType::Tel => ensure(
            value.chars().all(|c| c.is_ascii_digit() || " +-().".contains(c))
                && value.chars().filter(char::is_ascii_digit).count() >= 3,
            InputError::InvalidTel,
        ),
        FieldType::Select => ensure(field.options.iter().any(|o| o == value), InputError::InvalidChoice),
        FieldType::Text | FieldType::Textarea | FieldType::Checkbox => Ok(()),
    }
}

fn ensure(condition: bool, error: InputError) -> Result<(), InputError> {
    if condition { Ok(()) } else { Err(error) }
}

/// Caractères de contrôle (sauf saut de ligne et tabulation dans un
/// textarea) et caractères de contrôle bidirectionnel (usurpation visuelle).
fn forbidden_char(c: char, multiline: bool) -> bool {
    if multiline && (c == '\n' || c == '\t') {
        return false;
    }
    c.is_control() || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{self, FormDefaults, Mode};

    fn form(text: &str) -> Form {
        let forms = forms::resolve(forms::parse(text).unwrap(), &FormDefaults::default(), Mode::Render).unwrap();
        forms.into_values().next().unwrap()
    }

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    fn code(r: Result<Submission, Rejection>) -> &'static str {
        match r {
            Err(Rejection::Invalid { error, .. }) => error.code(),
            Err(Rejection::Spam) => "spam",
            Ok(_) => "ok",
        }
    }

    #[test]
    fn default_form_happy_path() {
        let f = form("[main]");
        let sub = validate(
            &f,
            &pairs(&[
                ("name", " Ada "),
                ("email", "ada@exemple.fr"),
                ("message", "Bonjour\r\nça va ?"),
                ("website", ""),
                ("_token", "abc"),
            ]),
        )
        .unwrap();
        assert_eq!(sub.entries[0].value, "Ada");
        assert_eq!(sub.entries[2].value, "Bonjour\nça va ?");
        assert_eq!(sub.reply_to.unwrap().email.to_string(), "ada@exemple.fr");
        assert_eq!(sub.token.as_deref(), Some("abc"));
    }

    #[test]
    fn rejections() {
        let f = form("[main]");
        let ok = [("name", "Ada"), ("email", "ada@exemple.fr"), ("message", "Salut")];
        let with = |extra: &[(&str, &str)]| {
            let mut p: Vec<(&str, &str)> =
                ok.iter().filter(|(k, _)| !extra.iter().any(|(e, _)| e == k)).copied().collect();
            p.extend_from_slice(extra);
            validate(&f, &pairs(&p))
        };
        assert_eq!(code(with(&[])), "ok");
        assert_eq!(code(with(&[("website", "http://spam")])), "spam");
        assert_eq!(code(with(&[("admin", "1")])), "unknown_field");
        assert_eq!(code(with(&[("name", "")])), "missing_field");
        assert_eq!(code(with(&[("email", "pas-un-email")])), "invalid_email");
        assert_eq!(code(with(&[("email", "a@b.fr\r\nBcc: x@y.fr")])), "invalid_characters");
        assert_eq!(code(with(&[("name", "Ada\nBcc: x@y.fr")])), "invalid_characters");
        assert_eq!(code(with(&[("name", "evil\u{202E}txt")])), "invalid_characters");
        let long = "x".repeat(201);
        assert_eq!(code(with(&[("name", long.as_str())])), "too_long");
        let dup = pairs(&[("name", "a"), ("name", "b"), ("email", "a@b.fr"), ("message", "m")]);
        assert_eq!(code(validate(&f, &dup)), "duplicate_field");
    }

    #[test]
    fn typed_fields() {
        let f = form(
            r#"
            [f]
            subject_field = "sujet"
            [[f.fields]]
            name = "sujet"
            [[f.fields]]
            name = "tel"
            type = "tel"
            [[f.fields]]
            name = "site"
            type = "url"
            [[f.fields]]
            name = "choix"
            type = "select"
            options = ["a", "b"]
            [[f.fields]]
            name = "rgpd"
            type = "checkbox"
            required = true
            "#,
        );
        let base = [
            ("sujet", "Devis"),
            ("tel", "+33 6 12 34 56 78"),
            ("site", "https://x.fr"),
            ("choix", "a"),
            ("rgpd", "on"),
        ];
        let sub = validate(&f, &pairs(&base)).unwrap();
        assert_eq!(sub.subject_extra.as_deref(), Some("Devis"));
        assert_eq!(sub.entries[4].value, "oui");

        let swap = |k: &str, v: &'static str| {
            let p: Vec<(&str, &str)> = base.iter().map(|&(bk, bv)| if bk == k { (bk, v) } else { (bk, bv) }).collect();
            code(validate(&f, &pairs(&p)))
        };
        assert_eq!(swap("tel", "appelle-moi"), "invalid_tel");
        assert_eq!(swap("site", "javascript:alert(1)"), "invalid_url");
        assert_eq!(swap("choix", "c"), "invalid_choice");
        assert_eq!(swap("rgpd", ""), "missing_field");
    }
}
