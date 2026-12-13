//! Tests d'intégration de l'API HTTP, avec un faux transport mail et une
//! horloge contrôlée : aucun réseau, aucune attente réelle.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{HeaderMap, Request, StatusCode, header};
use contact::clock::Clock;
use contact::forms::{self, FormDefaults, Mode};
use contact::http::{self, HttpConfig};
use contact::mail::MailSender;
use contact::service::ContactService;
use contact::token::Signer;
use http_body_util::BodyExt;
use lettre::Message;
use tower::ServiceExt;

const ORIGIN: &str = "https://exemple.fr";
const VALID: &str = "name=Ada&email=ada%40exemple.fr&message=Bonjour+%21&website=";

#[derive(Clone, Default)]
struct FakeMailer {
    sent: Arc<Mutex<Vec<String>>>,
    fail: Arc<AtomicBool>,
}

impl FakeMailer {
    fn sent(&self) -> Vec<String> {
        self.sent.lock().unwrap().clone()
    }
}

impl MailSender for FakeMailer {
    async fn send(&self, message: Message) -> Result<(), String> {
        if self.fail.load(Ordering::SeqCst) {
            return Err("serveur SMTP indisponible".into());
        }
        self.sent.lock().unwrap().push(String::from_utf8(message.formatted()).unwrap());
        Ok(())
    }
}

#[derive(Clone)]
struct FakeClock {
    base: Instant,
    offset: Arc<AtomicU64>,
}

impl FakeClock {
    fn advance(&self, secs: u64) {
        self.offset.fetch_add(secs, Ordering::SeqCst);
    }
}

impl Clock for FakeClock {
    fn unix_secs(&self) -> u64 {
        1_700_000_000 + self.offset.load(Ordering::SeqCst)
    }

    fn instant(&self) -> Instant {
        self.base + Duration::from_secs(self.offset.load(Ordering::SeqCst))
    }
}

struct Harness {
    app: Router,
    mailer: FakeMailer,
    clock: FakeClock,
}

struct Reply {
    status: StatusCode,
    headers: HeaderMap,
    body: String,
}

impl Harness {
    fn new(config: &str) -> Self {
        Self::with_proxy(config, false)
    }

    fn with_proxy(config: &str, trust_proxy: bool) -> Self {
        let defaults = FormDefaults { to: vec!["moi@exemple.fr".into()], allowed_origins: vec![ORIGIN.into()] };
        let forms = forms::resolve(forms::parse(config).unwrap(), &defaults, Mode::Serve).unwrap();
        let mailer = FakeMailer::default();
        let clock = FakeClock { base: Instant::now(), offset: Arc::default() };
        let service = Arc::new(ContactService::new(
            forms,
            "Site <site@exemple.fr>".parse().unwrap(),
            Signer::new(vec![7; 32]),
            mailer.clone(),
            clock.clone(),
        ));
        let config = HttpConfig { base_path: "/api/contact".into(), max_body: 1024, trust_proxy };
        let app = http::router(service, &config).layer(MockConnectInfo(SocketAddr::from(([203, 0, 113, 1], 4000))));
        Harness { app, mailer, clock }
    }

    async fn call(&self, req: Request<Body>) -> Reply {
        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let headers = res.headers().clone();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        Reply { status, headers, body: String::from_utf8_lossy(&bytes).into_owned() }
    }

    async fn post(&self, form: &str, body: &str) -> Reply {
        self.call(post(form).body(Body::from(body.to_string())).unwrap()).await
    }

    async fn token(&self, form: &str) -> String {
        let reply = self.call(Request::get(format!("/api/contact/{form}/token")).body(Body::empty()).unwrap()).await;
        assert_eq!(reply.status, StatusCode::OK);
        let json: serde_json::Value = serde_json::from_str(&reply.body).unwrap();
        json["token"].as_str().unwrap().to_string()
    }
}

fn post(form: &str) -> axum::http::request::Builder {
    Request::post(format!("/api/contact/{form}"))
        .header(header::ORIGIN, ORIGIN)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
}

fn location(reply: &Reply) -> &str {
    reply.headers.get(header::LOCATION).and_then(|v| v.to_str().ok()).unwrap_or("")
}

#[tokio::test]
async fn valid_submission_sends_mail_and_redirects() {
    let h = Harness::new("[main]\nredirect = \"/merci/\"\nsubject = \"Contact\"");
    let reply = h.post("main", VALID).await;
    assert_eq!(reply.status, StatusCode::SEE_OTHER);
    assert_eq!(location(&reply), "/merci/");

    let sent = h.mailer.sent();
    assert_eq!(sent.len(), 1);
    let mail = &sent[0];
    assert!(mail.contains("From: Site <site@exemple.fr>"), "{mail}");
    assert!(mail.contains("To: moi@exemple.fr"), "{mail}");
    assert!(mail.contains("Reply-To: ada@exemple.fr"), "{mail}");
    assert!(mail.contains("Subject: Contact"), "{mail}");
    assert!(mail.contains("Bonjour !"), "{mail}");
}

#[tokio::test]
async fn without_redirect_returns_a_minimal_page() {
    let h = Harness::new("[main]");
    let reply = h.post("main", VALID).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(reply.body.contains("Message envoyé"));
}

#[tokio::test]
async fn json_clients_get_json() {
    let h = Harness::new("[main]\nredirect = \"/merci/\"");
    let req = post("main").header(header::ACCEPT, "application/json").body(Body::from(VALID)).unwrap();
    let reply = h.call(req).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.body, r#"{"ok":true}"#);

    let req = post("main").header(header::ACCEPT, "application/json").body(Body::from("name=Ada")).unwrap();
    let reply = h.call(req).await;
    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(reply.body, r#"{"ok":false,"error":"missing_field","field":"email"}"#);
}

#[tokio::test]
async fn invalid_input_redirects_to_error_page() {
    let h = Harness::new("[main]\nerror_redirect = \"/erreur/\"");
    let reply = h.post("main", "name=Ada&email=nope&message=Salut").await;
    assert_eq!(reply.status, StatusCode::SEE_OTHER);
    assert_eq!(location(&reply), "/erreur/?error=invalid_email&field=email");
    assert!(h.mailer.sent().is_empty());
}

#[tokio::test]
async fn unknown_fields_are_rejected() {
    let h = Harness::new("[main]");
    let reply = h.post("main", &format!("{VALID}&bcc=x%40y.fr")).await;
    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(reply.body.contains("unknown_field"));
    assert!(h.mailer.sent().is_empty());
}

#[tokio::test]
async fn honeypot_pretends_success_without_sending() {
    let h = Harness::new("[main]\nredirect = \"/merci/\"");
    let body = VALID.replace("website=", "website=http%3A%2F%2Fspam.example");
    let reply = h.post("main", &body).await;
    assert_eq!(reply.status, StatusCode::SEE_OTHER);
    assert_eq!(location(&reply), "/merci/");
    assert!(h.mailer.sent().is_empty());
}

#[tokio::test]
async fn foreign_or_missing_origin_is_forbidden() {
    let h = Harness::new("[main]");
    let req = Request::post("/api/contact/main")
        .header(header::ORIGIN, "https://evil.example")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(VALID))
        .unwrap();
    assert_eq!(h.call(req).await.status, StatusCode::FORBIDDEN);

    let req = Request::post("/api/contact/main")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(VALID))
        .unwrap();
    assert_eq!(h.call(req).await.status, StatusCode::FORBIDDEN);

    let req = Request::post("/api/contact/main")
        .header(header::REFERER, "https://exemple.fr/contact/")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(VALID))
        .unwrap();
    assert_eq!(h.call(req).await.status, StatusCode::OK);
    assert_eq!(h.mailer.sent().len(), 1);
}

#[tokio::test]
async fn rate_limit_per_ip_resets_after_an_hour() {
    let h = Harness::new("[main]\nrate_limit = 2");
    assert_eq!(h.post("main", VALID).await.status, StatusCode::OK);
    assert_eq!(h.post("main", VALID).await.status, StatusCode::OK);
    assert_eq!(h.post("main", VALID).await.status, StatusCode::TOO_MANY_REQUESTS);
    h.clock.advance(3600);
    assert_eq!(h.post("main", VALID).await.status, StatusCode::OK);
    assert_eq!(h.mailer.sent().len(), 3);
}

#[tokio::test]
async fn rate_limit_uses_forwarded_ip_behind_proxy() {
    let h = Harness::with_proxy("[main]\nrate_limit = 1", true);
    for ip in ["198.51.100.1", "198.51.100.2"] {
        let req = post("main").header("x-forwarded-for", ip).body(Body::from(VALID)).unwrap();
        assert_eq!(h.call(req).await.status, StatusCode::OK, "{ip}");
    }
    let req = post("main").header("x-forwarded-for", "198.51.100.1").body(Body::from(VALID)).unwrap();
    assert_eq!(h.call(req).await.status, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn token_flow() {
    let h = Harness::new("[main]\ntoken = \"required\"");
    assert!(h.post("main", VALID).await.body.contains("token_missing"));

    let token = h.token("main").await;
    let body = format!("{VALID}&_token={token}");
    assert!(h.post("main", &body).await.body.contains("too_fast"));

    h.clock.advance(5);
    assert_eq!(h.post("main", &body).await.status, StatusCode::OK);

    h.clock.advance(2 * 24 * 3600);
    assert!(h.post("main", &body).await.body.contains("token_expired"));

    let forged = format!("{VALID}&_token=1700000000.{}", "0".repeat(64));
    assert!(h.post("main", &forged).await.body.contains("token_invalid"));
    assert_eq!(h.mailer.sent().len(), 1);
}

#[tokio::test]
async fn optional_token_accepts_no_js_but_checks_a_present_token() {
    let h = Harness::new("[main]");
    assert_eq!(h.post("main", VALID).await.status, StatusCode::OK);
    assert!(h.post("main", &format!("{VALID}&_token=bidon")).await.body.contains("token_invalid"));
}

#[tokio::test]
async fn token_is_bound_to_its_form() {
    let h = Harness::new("[a]\ntoken = \"required\"\n[b]\ntoken = \"required\"");
    let token = h.token("a").await;
    h.clock.advance(5);
    assert!(h.post("b", &format!("{VALID}&_token={token}")).await.body.contains("token_invalid"));
}

#[tokio::test]
async fn unknown_form_is_not_found() {
    let h = Harness::new("[main]");
    assert_eq!(h.post("nope", VALID).await.status, StatusCode::NOT_FOUND);
    let reply = h.call(Request::get("/api/contact/nope/token").body(Body::empty()).unwrap()).await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn only_urlencoded_bodies_are_accepted() {
    let h = Harness::new("[main]");
    let req = Request::post("/api/contact/main")
        .header(header::ORIGIN, ORIGIN)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"name":"Ada"}"#))
        .unwrap();
    assert_eq!(h.call(req).await.status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
}

#[tokio::test]
async fn oversized_body_is_rejected() {
    let h = Harness::new("[main]");
    let body = format!("{VALID}{}", "x".repeat(2048));
    assert_eq!(h.post("main", &body).await.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert!(h.mailer.sent().is_empty());
}

#[tokio::test]
async fn smtp_failure_is_reported_without_details() {
    let h = Harness::new("[main]");
    h.mailer.fail.store(true, Ordering::SeqCst);
    let reply = h.post("main", VALID).await;
    assert_eq!(reply.status, StatusCode::BAD_GATEWAY);
    assert!(reply.body.contains("send_failed"));
    assert!(!reply.body.contains("indisponible"));
}

#[tokio::test]
async fn wrong_method_is_rejected() {
    let h = Harness::new("[main]");
    let reply = h.call(Request::get("/api/contact/main").body(Body::empty()).unwrap()).await;
    assert_eq!(reply.status, StatusCode::METHOD_NOT_ALLOWED);
}

#[tokio::test]
async fn healthz_and_security_headers() {
    let h = Harness::new("[main]");
    let reply = h.call(Request::get("/healthz").body(Body::empty()).unwrap()).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.body, "ok");
    assert_eq!(reply.headers["cache-control"], "no-store");
    assert_eq!(reply.headers["x-content-type-options"], "nosniff");
    assert_eq!(reply.headers["x-frame-options"], "DENY");
    assert!(reply.headers.contains_key("content-security-policy"));
}

#[tokio::test]
async fn client_supplied_field_names_are_never_echoed() {
    let h = Harness::new("[main]\nerror_redirect = \"/erreur/\"");
    let reply = h.post("main", &format!("{VALID}&x%26y%3D1=1")).await;
    assert_eq!(location(&reply), "/erreur/?error=unknown_field");
}

#[tokio::test]
async fn error_page_escapes_nothing_from_the_client() {
    // Le nom de champ inconnu vient du client : il ne doit jamais être
    // réinjecté tel quel dans la page HTML.
    let h = Harness::new("[main]");
    let reply = h.post("main", "%3Cscript%3E=1").await;
    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(!reply.body.contains("<script>"), "{}", reply.body);
}
