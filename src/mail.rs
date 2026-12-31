//! Composition du mail et envoi via un serveur SMTP existant (client SMTP,
//! pas de serveur mail).

use std::future::Future;

use lettre::message::Mailbox;
use lettre::message::header::ContentType;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

use crate::forms::Form;
use crate::settings::{Security, SmtpSettings};
use crate::validate::Submission;

/// Transport d'un mail déjà composé.
pub trait MailSender: Send + Sync + 'static {
    fn send(&self, message: Message) -> impl Future<Output = Result<(), String>> + Send;
}

pub struct SmtpMailer {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    timeout: std::time::Duration,
}

impl SmtpMailer {
    pub fn new(s: &SmtpSettings) -> Result<Self, String> {
        let builder = match s.security {
            Security::Tls => AsyncSmtpTransport::<Tokio1Executor>::relay(&s.host),
            Security::StartTls => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&s.host),
            Security::None => Ok(AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&s.host)),
        };
        let mut builder = builder.map_err(|e| format!("SMTP : {e}"))?.port(s.port).timeout(Some(s.timeout));
        if let Some((user, pass)) = &s.credentials {
            builder = builder.credentials(Credentials::new(user.clone(), pass.clone()));
        }
        Ok(SmtpMailer { transport: builder.build(), timeout: s.timeout })
    }

    pub async fn test_connection(&self) -> Result<bool, String> {
        self.transport.test_connection().await.map_err(|e| e.to_string())
    }
}

impl MailSender for SmtpMailer {
    async fn send(&self, message: Message) -> Result<(), String> {
        // Filet de sécurité au-delà des timeouts propres à chaque commande SMTP.
        match tokio::time::timeout(self.timeout * 2, self.transport.send(message)).await {
            Err(_) => Err("délai dépassé".into()),
            Ok(res) => res.map(|_| ()).map_err(|e| e.to_string()),
        }
    }
}

/// Compose le mail : expéditeur = notre compte, `Reply-To` = le visiteur.
pub fn compose(from: &Mailbox, form_id: &str, form: &Form, sub: &Submission) -> Result<Message, String> {
    let mut subject = form.subject.clone().unwrap_or_else(|| format!("Nouveau message ({form_id})"));
    if let Some(extra) = &sub.subject_extra {
        subject = format!("{subject} : {extra}");
    }
    let mut builder = Message::builder().from(from.clone()).subject(subject).header(ContentType::TEXT_PLAIN);
    for to in &form.recipients {
        builder = builder.to(to.clone());
    }
    if let Some(reply_to) = &sub.reply_to {
        builder = builder.reply_to(reply_to.clone());
    }
    builder.body(body(form_id, sub)).map_err(|e| e.to_string())
}

/// Champs d'une ligne d'abord, puis les textes longs.
fn body(form_id: &str, sub: &Submission) -> String {
    let mut out = format!("Nouveau message via le formulaire « {form_id} ».\n\n");
    for e in sub.entries.iter().filter(|e| !e.multiline) {
        out.push_str(&format!("{} : {}\n", e.label, e.value));
    }
    for e in sub.entries.iter().filter(|e| e.multiline) {
        out.push_str(&format!("\n{} :\n{}\n", e.label, e.value));
    }
    out
}

/// Fixed confirmation to the visitor. Never include submitted text here.
pub fn confirmation(from: &Mailbox, form: &Form, sub: &Submission) -> Option<Message> {
    let visitor = sub.reply_to.clone()?;
    let mut builder = Message::builder()
        .from(from.clone())
        .to(visitor)
        .subject(form.confirm_subject.clone()?)
        .header(ContentType::TEXT_PLAIN);
    if let Some(own) = form.recipients.first() {
        builder = builder.reply_to(own.clone());
    }
    builder.body(form.confirm_body.clone()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{self, FormDefaults, Mode};
    use crate::validate::validate;

    fn compose_default(config: &str, pairs: &[(&str, &str)]) -> String {
        let defaults =
            FormDefaults { to: vec!["moi@exemple.fr".into()], allowed_origins: vec!["https://exemple.fr".into()] };
        let forms = forms::resolve(forms::parse(config).unwrap(), &defaults, Mode::Serve).unwrap();
        let (id, form) = forms.iter().next().unwrap();
        let pairs: Vec<_> = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let sub = validate(form, &pairs).unwrap();
        let from: Mailbox = "Site <site@exemple.fr>".parse().unwrap();
        String::from_utf8(compose(&from, id, form, &sub).unwrap().formatted()).unwrap()
    }

    #[test]
    fn message_headers_and_body() {
        let raw = compose_default(
            "[main]\nsubject = \"Contact\"",
            &[("name", "Ada"), ("email", "ada@exemple.fr"), ("message", "Ligne 1\nLigne 2")],
        );
        assert!(raw.contains("From: Site <site@exemple.fr>"), "{raw}");
        assert!(raw.contains("Reply-To: ada@exemple.fr"), "{raw}");
        assert!(raw.contains("To: moi@exemple.fr"), "{raw}");
        assert!(raw.contains("Subject: Contact"), "{raw}");
        assert!(raw.contains("Nom : Ada"), "{raw}");
        assert!(raw.contains("Ligne 1"), "{raw}");
    }

    #[test]
    fn subject_field_is_appended() {
        let raw = compose_default(
            "[f]\nsubject = \"Devis\"\nsubject_field = \"sujet\"\n[[f.fields]]\nname = \"sujet\"",
            &[("sujet", "Site vitrine")],
        );
        assert!(raw.contains("Subject: Devis : Site vitrine"), "{raw}");
        assert!(!raw.contains("Reply-To"), "{raw}");
    }
}
