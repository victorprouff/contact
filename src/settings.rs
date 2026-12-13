//! Réglages du service, lus dans l'environnement. Les secrets acceptent la
//! variante `<NOM>_FILE` pour les secrets Docker.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use lettre::message::Mailbox;

use crate::forms::FormDefaults;

const DEFAULT_FORMS_PATH: &str = "/etc/contact/forms.toml";
const DEFAULT_LISTEN: &str = "0.0.0.0:8080";
const DEFAULT_BASE_PATH: &str = "/api/contact";
const MIN_SECRET_LEN: usize = 32;

/// Source des variables : l'environnement réel, ou une table en test.
pub trait Env {
    fn get(&self, name: &str) -> Option<String>;
}

pub struct ProcessEnv;

impl Env for ProcessEnv {
    fn get(&self, name: &str) -> Option<String> {
        std::env::var(name).ok()
    }
}

pub struct Settings {
    pub listen: SocketAddr,
    pub base_path: String,
    pub forms_path: PathBuf,
    pub forms_path_explicit: bool,
    pub trust_proxy: bool,
    pub max_body: usize,
    pub secret: Option<Vec<u8>>,
    pub form_defaults: FormDefaults,
}

impl Settings {
    pub fn from_env(env: &impl Env) -> Result<Self, String> {
        let r = Reader(env);
        let listen = r.str("CONTACT_LISTEN").unwrap_or_else(|| DEFAULT_LISTEN.into());
        let listen = listen.parse().map_err(|e| format!("CONTACT_LISTEN : {e}"))?;
        let base_path = r.str("CONTACT_BASE_PATH").unwrap_or_else(|| DEFAULT_BASE_PATH.into());
        let base_path = base_path.trim_end_matches('/').to_string();
        if !base_path.starts_with('/') || base_path.contains(['{', '}', '*', ' ']) {
            return Err("CONTACT_BASE_PATH doit commencer par / (ex. /api/contact)".into());
        }
        let secret = r.secret("CONTACT_SECRET")?.map(String::into_bytes);
        if secret.as_ref().is_some_and(|s| s.len() < MIN_SECRET_LEN) {
            return Err(format!("CONTACT_SECRET doit faire au moins {MIN_SECRET_LEN} caractères"));
        }
        let forms_env = r.str("CONTACT_FORMS");
        Ok(Settings {
            listen,
            base_path,
            forms_path_explicit: forms_env.is_some(),
            forms_path: forms_env.unwrap_or_else(|| DEFAULT_FORMS_PATH.into()).into(),
            trust_proxy: r.bool("CONTACT_TRUST_PROXY")?,
            max_body: r.num("CONTACT_MAX_BODY", 16 * 1024)?,
            secret,
            form_defaults: FormDefaults {
                to: r.list("CONTACT_TO"),
                allowed_origins: r.list("CONTACT_ALLOWED_ORIGINS"),
            },
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Security {
    /// TLS implicite (port 465).
    Tls,
    /// STARTTLS obligatoire (port 587).
    StartTls,
    /// Aucun chiffrement : uniquement pour un relais local ou des tests.
    None,
}

impl Security {
    fn default_port(self) -> u16 {
        match self {
            Security::Tls => 465,
            Security::StartTls => 587,
            Security::None => 25,
        }
    }
}

pub struct SmtpSettings {
    pub host: String,
    pub port: u16,
    pub security: Security,
    pub credentials: Option<(String, String)>,
    pub from: Mailbox,
    pub timeout: Duration,
}

impl SmtpSettings {
    pub fn from_env(env: &impl Env) -> Result<Self, String> {
        let r = Reader(env);
        let host = r.str("SMTP_HOST").ok_or("SMTP_HOST est obligatoire")?;
        let security = match r.str("SMTP_SECURITY").as_deref().unwrap_or("starttls") {
            "starttls" => Security::StartTls,
            "tls" => Security::Tls,
            "none" => Security::None,
            other => return Err(format!("SMTP_SECURITY inconnu : {other} (starttls, tls ou none)")),
        };
        let username = r.str("SMTP_USERNAME");
        let credentials = match (username.clone(), r.secret("SMTP_PASSWORD")?) {
            (Some(u), Some(p)) => Some((u, p)),
            (None, None) => None,
            _ => return Err("SMTP_USERNAME et SMTP_PASSWORD vont ensemble".into()),
        };
        let from = r
            .str("SMTP_FROM")
            .or(username)
            .ok_or("SMTP_FROM est obligatoire (ou SMTP_USERNAME si c'est une adresse)")?;
        let from = from.parse::<Mailbox>().map_err(|e| format!("SMTP_FROM invalide : {e}"))?;
        Ok(SmtpSettings {
            host,
            port: r.num("SMTP_PORT", security.default_port())?,
            security,
            credentials,
            from,
            timeout: Duration::from_secs(r.num("SMTP_TIMEOUT", 15)?),
        })
    }
}

/// Lecture typée des variables.
struct Reader<'a, E: Env>(&'a E);

impl<E: Env> Reader<'_, E> {
    fn str(&self, name: &str) -> Option<String> {
        self.0.get(name).map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
    }

    /// `NAME`, ou le contenu du fichier désigné par `NAME_FILE`.
    fn secret(&self, name: &str) -> Result<Option<String>, String> {
        if let Some(v) = self.str(name) {
            return Ok(Some(v));
        }
        let Some(path) = self.str(&format!("{name}_FILE")) else { return Ok(None) };
        std::fs::read_to_string(&path)
            .map(|s| Some(s.trim_end_matches(['\r', '\n']).to_string()))
            .map_err(|e| format!("{name}_FILE ({path}) : {e}"))
    }

    fn list(&self, name: &str) -> Vec<String> {
        self.str(name)
            .map(|v| v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect())
            .unwrap_or_default()
    }

    fn bool(&self, name: &str) -> Result<bool, String> {
        match self.str(name).as_deref() {
            None | Some("0" | "false" | "no") => Ok(false),
            Some("1" | "true" | "yes") => Ok(true),
            Some(v) => Err(format!("{name} : booléen attendu (true/false), reçu « {v} »")),
        }
    }

    fn num<T: std::str::FromStr>(&self, name: &str, default: T) -> Result<T, String> {
        match self.str(name) {
            None => Ok(default),
            Some(v) => v.parse().map_err(|_| format!("{name} : nombre attendu, reçu « {v} »")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct MapEnv(HashMap<&'static str, &'static str>);

    impl Env for MapEnv {
        fn get(&self, name: &str) -> Option<String> {
            self.0.get(name).map(|v| v.to_string())
        }
    }

    fn env(pairs: &[(&'static str, &'static str)]) -> MapEnv {
        MapEnv(pairs.iter().copied().collect())
    }

    #[test]
    fn settings_defaults() {
        let s = Settings::from_env(&env(&[])).unwrap();
        assert_eq!(s.listen.to_string(), DEFAULT_LISTEN);
        assert_eq!(s.base_path, DEFAULT_BASE_PATH);
        assert!(!s.forms_path_explicit);
        assert!(!s.trust_proxy);
        assert!(s.secret.is_none());
    }

    #[test]
    fn settings_from_values() {
        let s = Settings::from_env(&env(&[
            ("CONTACT_BASE_PATH", "/contact/"),
            ("CONTACT_TRUST_PROXY", "true"),
            ("CONTACT_FORMS", "/tmp/f.toml"),
            ("CONTACT_TO", "a@x.fr, b@x.fr"),
        ]))
        .unwrap();
        assert_eq!(s.base_path, "/contact");
        assert!(s.trust_proxy);
        assert!(s.forms_path_explicit);
        assert_eq!(s.form_defaults.to, ["a@x.fr", "b@x.fr"]);
    }

    #[test]
    fn settings_errors() {
        for bad in [
            ("CONTACT_LISTEN", "nope"),
            ("CONTACT_BASE_PATH", "api"),
            ("CONTACT_TRUST_PROXY", "peut-être"),
            ("CONTACT_SECRET", "trop-court"),
            ("CONTACT_MAX_BODY", "-1"),
        ] {
            assert!(Settings::from_env(&env(&[bad])).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn smtp_settings() {
        let s = SmtpSettings::from_env(&env(&[
            ("SMTP_HOST", "smtp.x.fr"),
            ("SMTP_USERNAME", "site@x.fr"),
            ("SMTP_PASSWORD", "secret"),
        ]))
        .unwrap();
        assert_eq!(s.port, 587);
        assert_eq!(s.security, Security::StartTls);
        assert_eq!(s.from.email.to_string(), "site@x.fr");

        let s = SmtpSettings::from_env(&env(&[("SMTP_HOST", "h"), ("SMTP_SECURITY", "tls"), ("SMTP_FROM", "a@x.fr")]))
            .unwrap();
        assert_eq!(s.port, 465);
        assert!(s.credentials.is_none());

        assert!(SmtpSettings::from_env(&env(&[])).is_err());
        assert!(SmtpSettings::from_env(&env(&[("SMTP_HOST", "h"), ("SMTP_USERNAME", "a@x.fr")])).is_err());
        assert!(
            SmtpSettings::from_env(&env(&[("SMTP_HOST", "h"), ("SMTP_FROM", "a@x.fr"), ("SMTP_SECURITY", "ssl")]))
                .is_err()
        );
    }
}
