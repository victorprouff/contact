//! Cas d'usage « recevoir un message », indépendant du transport HTTP.
//!
//! Enchaîne les contrôles du moins au plus coûteux : formulaire connu,
//! origine, limite par IP, type de contenu, validation, jeton, envoi.

use std::net::IpAddr;

use lettre::message::Mailbox;

use crate::clock::Clock;
use crate::forms::{Form, Forms, TokenPolicy};
use crate::mail::{MailSender, compose, confirmation};
use crate::origin;
use crate::ratelimit::RateLimiter;
use crate::token::{Signer, TokenError};
use crate::validate::{InputError, Rejection, validate};

/// Un envoi tel que reçu, déjà extrait de la requête HTTP.
pub struct SubmitRequest<'a> {
    pub form_id: &'a str,
    pub origin: Option<&'a str>,
    pub referer: Option<&'a str>,
    pub client_ip: IpAddr,
    pub urlencoded: bool,
    pub body: &'a [u8],
}

#[derive(Debug, PartialEq, Eq)]
pub enum Accepted {
    Sent,
    /// Spam détecté : on répond comme un succès, sans rien envoyer.
    Ignored,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    UnknownForm,
    ForbiddenOrigin,
    RateLimited,
    UnsupportedContentType,
    Invalid {
        error: InputError,
        field: Option<String>,
    },
    TokenMissing,
    Token(TokenError),
    /// Le détail est journalisé, jamais renvoyé au client.
    SendFailed(String),
}

impl Refusal {
    pub fn code(&self) -> &'static str {
        match self {
            Refusal::UnknownForm => "unknown_form",
            Refusal::ForbiddenOrigin => "forbidden_origin",
            Refusal::RateLimited => "rate_limited",
            Refusal::UnsupportedContentType => "unsupported_content_type",
            Refusal::Invalid { error, .. } => error.code(),
            Refusal::TokenMissing => "token_missing",
            Refusal::Token(e) => e.code(),
            Refusal::SendFailed(_) => "send_failed",
        }
    }

    pub fn field(&self) -> Option<&str> {
        match self {
            Refusal::Invalid { field, .. } => field.as_deref(),
            _ => None,
        }
    }
}

pub struct ContactService<M: MailSender, C: Clock> {
    forms: Forms,
    from: Mailbox,
    signer: Signer,
    limiter: RateLimiter,
    mailer: M,
    clock: C,
}

impl<M: MailSender, C: Clock> ContactService<M, C> {
    pub fn new(forms: Forms, from: Mailbox, signer: Signer, mailer: M, clock: C) -> Self {
        ContactService { forms, from, signer, limiter: RateLimiter::new(), mailer, clock }
    }

    pub fn form(&self, id: &str) -> Option<&Form> {
        self.forms.get(id)
    }

    pub fn issue_token(&self, form_id: &str) -> Option<String> {
        self.forms.contains_key(form_id).then(|| self.signer.issue(form_id, self.clock.unix_secs()))
    }

    /// Libère la mémoire des fenêtres de limitation expirées.
    pub fn purge_expired(&self) {
        self.limiter.purge(self.clock.instant());
    }

    pub async fn submit(&self, req: SubmitRequest<'_>) -> Result<Accepted, Refusal> {
        let form = self.form(req.form_id).ok_or(Refusal::UnknownForm)?;
        if !origin::is_allowed(&form.origins, req.origin, req.referer) {
            return Err(Refusal::ForbiddenOrigin);
        }
        if !self.limiter.check(req.client_ip, req.form_id, form.rate_limit, self.clock.instant()) {
            return Err(Refusal::RateLimited);
        }
        if !req.urlencoded {
            return Err(Refusal::UnsupportedContentType);
        }

        let pairs: Vec<(String, String)> = form_urlencoded::parse(req.body).into_owned().collect();
        let submission = match validate(form, &pairs) {
            Ok(s) => s,
            Err(Rejection::Spam) => return Ok(Accepted::Ignored),
            Err(Rejection::Invalid { error, field }) => return Err(Refusal::Invalid { error, field }),
        };
        self.check_token(req.form_id, form, submission.token.as_deref())?;

        let message = compose(&self.from, req.form_id, form, &submission).map_err(Refusal::SendFailed)?;
        self.mailer.send(message).await.map_err(Refusal::SendFailed)?;

        if let Some(reply) = confirmation(&self.from, form, &submission) {
            self.mailer.send(reply).await.map_err(Refusal::SendFailed)?;
        }

        Ok(Accepted::Sent)
    }

    fn check_token(&self, form_id: &str, form: &Form, token: Option<&str>) -> Result<(), Refusal> {
        match (form.token, token) {
            (TokenPolicy::Off, _) | (TokenPolicy::Optional, None) => Ok(()),
            (TokenPolicy::Required, None) => Err(Refusal::TokenMissing),
            (_, Some(t)) => self
                .signer
                .verify(form_id, t, self.clock.unix_secs(), form.min_seconds, form.max_seconds)
                .map_err(Refusal::Token),
        }
    }
}
