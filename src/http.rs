//! Couche HTTP : traduit les requêtes en [`SubmitRequest`] et les résultats
//! du service en réponses. Aucune règle métier ici.
//!
//! - `GET  <base>/<form>/token` : délivre un jeton horodaté signé.
//! - `POST <base>/<form>`       : reçoit l'envoi (urlencoded).
//! - `GET  /healthz`
//!
//! Réponse : redirection 303 (navigation classique, sans JS), page HTML
//! minimale si aucune redirection n'est configurée, ou JSON si la requête
//! annonce `Accept: application/json`.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{ConnectInfo, DefaultBodyLimit, Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Serialize;

use crate::clock::Clock;
use crate::forms::Form;
use crate::mail::MailSender;
use crate::render::escape;
use crate::service::{Accepted, ContactService, Refusal, SubmitRequest};

pub struct HttpConfig {
    pub base_path: String,
    pub max_body: usize,
    /// Lire l'IP client dans `X-Forwarded-For` (derrière un reverse proxy).
    pub trust_proxy: bool,
}

struct AppState<M: MailSender, C: Clock> {
    service: Arc<ContactService<M, C>>,
    trust_proxy: bool,
}

// `derive(Clone)` exigerait `M: Clone` et `C: Clone`, inutilement.
impl<M: MailSender, C: Clock> Clone for AppState<M, C> {
    fn clone(&self) -> Self {
        AppState { service: self.service.clone(), trust_proxy: self.trust_proxy }
    }
}

pub fn router<M: MailSender, C: Clock>(service: Arc<ContactService<M, C>>, config: &HttpConfig) -> Router {
    let base = &config.base_path;
    Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route(&format!("{base}/{{form}}"), post(submit::<M, C>))
        .route(&format!("{base}/{{form}}/token"), get(token::<M, C>))
        .layer(DefaultBodyLimit::max(config.max_body))
        .layer(axum::middleware::map_response(security_headers))
        .with_state(AppState { service, trust_proxy: config.trust_proxy })
}

async fn security_headers(mut res: Response) -> Response {
    let h = res.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'"),
    );
    res
}

#[derive(Serialize)]
struct TokenReply {
    token: String,
}

async fn token<M: MailSender, C: Clock>(State(state): State<AppState<M, C>>, Path(form_id): Path<String>) -> Response {
    match state.service.issue_token(&form_id) {
        Some(token) => Json(TokenReply { token }).into_response(),
        None => Responder { form: None, json: true }.refused(&Refusal::UnknownForm),
    }
}

async fn submit<M: MailSender, C: Clock>(
    State(state): State<AppState<M, C>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(form_id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let request = SubmitRequest {
        form_id: &form_id,
        origin: header_str(&headers, header::ORIGIN),
        referer: header_str(&headers, header::REFERER),
        client_ip: client_ip(peer, &headers, state.trust_proxy),
        urlencoded: is_urlencoded(&headers),
        body: &body,
    };
    let result = state.service.submit(request).await;
    log(&form_id, &result);

    let responder = Responder { form: state.service.form(&form_id), json: wants_json(&headers) };
    match result {
        Ok(_) => responder.accepted(),
        Err(refusal) => responder.refused(&refusal),
    }
}

/// Journal minimal : ni IP, ni contenu (aucune donnée personnelle).
fn log(form_id: &str, result: &Result<Accepted, Refusal>) {
    match result {
        Ok(Accepted::Sent) => eprintln!("[{form_id}] message envoyé"),
        Ok(Accepted::Ignored) => eprintln!("[{form_id}] ignoré : honeypot rempli"),
        Err(Refusal::SendFailed(detail)) => eprintln!("[{form_id}] échec d'envoi : {detail}"),
        Err(refusal) => eprintln!("[{form_id}] refusé : {}", refusal.code()),
    }
}

fn status_of(refusal: &Refusal) -> StatusCode {
    match refusal {
        Refusal::UnknownForm => StatusCode::NOT_FOUND,
        Refusal::ForbiddenOrigin => StatusCode::FORBIDDEN,
        Refusal::RateLimited => StatusCode::TOO_MANY_REQUESTS,
        Refusal::UnsupportedContentType => StatusCode::UNSUPPORTED_MEDIA_TYPE,
        Refusal::Invalid { .. } | Refusal::TokenMissing | Refusal::Token(_) => StatusCode::UNPROCESSABLE_ENTITY,
        Refusal::SendFailed(_) => StatusCode::BAD_GATEWAY,
    }
}

#[derive(Serialize)]
struct JsonReply<'a> {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    field: Option<&'a str>,
}

/// Choisit la forme de la réponse : JSON, redirection ou page minimale.
struct Responder<'a> {
    form: Option<&'a Form>,
    json: bool,
}

impl Responder<'_> {
    fn accepted(&self) -> Response {
        if self.json {
            return Json(JsonReply { ok: true, error: None, field: None }).into_response();
        }
        match self.form.and_then(|f| f.redirect.as_deref()) {
            Some(url) => Redirect::to(url).into_response(),
            None => page(StatusCode::OK, "Message envoyé", "Merci, votre message a bien été envoyé."),
        }
    }

    fn refused(&self, refusal: &Refusal) -> Response {
        let (status, code, field) = (status_of(refusal), refusal.code(), refusal.field());
        if self.json {
            return (status, Json(JsonReply { ok: false, error: Some(code), field })).into_response();
        }
        if let Some(url) = self.form.and_then(|f| f.error_redirect.as_deref()) {
            return Redirect::to(&error_url(url, code, field)).into_response();
        }
        let detail = field.map_or_else(|| code.to_string(), |f| format!("{code} : {f}"));
        page(
            status,
            "Erreur",
            &format!("Le message n'a pas pu être envoyé ({detail}). Revenez à la page précédente pour réessayer."),
        )
    }
}

/// `code` est une constante et `field` un nom de champ issu de la
/// configuration, validé au chargement (A-Z, a-z, 0-9, -, _) : rien à
/// encoder. Les noms venant du client ne remontent jamais jusqu'ici.
fn error_url(base: &str, code: &str, field: Option<&str>) -> String {
    let sep = if base.contains('?') { '&' } else { '?' };
    let mut url = format!("{base}{sep}error={code}");
    if let Some(f) = field {
        url.push_str("&field=");
        url.push_str(f);
    }
    url
}

fn page(status: StatusCode, title: &str, text: &str) -> Response {
    let html = format!(
        "<!doctype html><html lang=\"fr\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\">\
         <title>{t}</title><body style=\"font-family:sans-serif;max-width:40em;margin:4em auto;padding:0 1em\">\
         <h1>{t}</h1><p>{x}</p></body></html>",
        t = escape(title),
        x = escape(text),
    );
    (status, Html(html)).into_response()
}

fn header_str(headers: &HeaderMap, name: header::HeaderName) -> Option<&str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

fn wants_json(headers: &HeaderMap) -> bool {
    header_str(headers, header::ACCEPT).is_some_and(|a| a.contains("application/json"))
}

fn is_urlencoded(headers: &HeaderMap) -> bool {
    header_str(headers, header::CONTENT_TYPE)
        .is_some_and(|ct| ct.trim().to_ascii_lowercase().starts_with("application/x-www-form-urlencoded"))
}

/// Derrière un reverse proxy, l'IP client est la dernière entrée de
/// `X-Forwarded-For` : celle ajoutée par notre propre proxy.
fn client_ip(peer: SocketAddr, headers: &HeaderMap, trust_proxy: bool) -> IpAddr {
    if !trust_proxy {
        return peer.ip();
    }
    headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .next_back()
        .and_then(|v| v.rsplit(',').next())
        .and_then(|ip| ip.trim().parse().ok())
        .unwrap_or(peer.ip())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_ip_from_proxy() {
        let peer: SocketAddr = "172.18.0.2:5000".parse().unwrap();
        let mut h = HeaderMap::new();
        h.insert("x-forwarded-for", HeaderValue::from_static("1.1.1.1, 203.0.113.9"));
        assert_eq!(client_ip(peer, &h, true), "203.0.113.9".parse::<IpAddr>().unwrap());
        assert_eq!(client_ip(peer, &h, false), peer.ip());
        assert_eq!(client_ip(peer, &HeaderMap::new(), true), peer.ip());
    }

    #[test]
    fn error_url_appends_query() {
        assert_eq!(error_url("/erreur/", "too_long", Some("message")), "/erreur/?error=too_long&field=message");
        assert_eq!(error_url("/erreur/?lang=fr", "rate_limited", None), "/erreur/?lang=fr&error=rate_limited");
    }

    #[test]
    fn content_negotiation() {
        let mut h = HeaderMap::new();
        h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/x-www-form-urlencoded; charset=UTF-8"));
        h.insert(header::ACCEPT, HeaderValue::from_static("application/json"));
        assert!(is_urlencoded(&h));
        assert!(wants_json(&h));
        assert!(!is_urlencoded(&HeaderMap::new()));
    }
}
