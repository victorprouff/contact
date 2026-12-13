//! Point d'entrée : lecture des arguments et assemblage des dépendances.

use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use contact::clock::SystemClock;
use contact::forms::{self, DEFAULT_FORM_ID, Forms, Mode};
use contact::http::{self, HttpConfig};
use contact::mail::SmtpMailer;
use contact::render;
use contact::service::ContactService;
use contact::settings::{ProcessEnv, Settings, SmtpSettings};
use contact::token::Signer;

const USAGE: &str = "\
contact : formulaire de contact pour sites statiques

USAGE :
  contact [serve]               démarre le service
  contact check                 vérifie la configuration et la connexion SMTP
  contact render [FORM] [--base CHEMIN] [--no-style]
                                affiche le HTML du formulaire (défaut : main),
                                précédé de son style sauf avec --no-style
  contact healthcheck           interroge /healthz (pour Docker)
  contact --version | --help

Configuration : forms.toml (CONTACT_FORMS) + variables d'environnement.
Voir le README.
";

/// Version publiée : injectée au build par le workflow de release à partir du
/// tag git (`CONTACT_VERSION`), seule source de vérité. « dev » sinon.
const VERSION: &str = match option_env!("CONTACT_VERSION") {
    Some(v) => v,
    None => "dev",
};

const PURGE_INTERVAL: Duration = Duration::from_secs(600);

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        None | Some("serve") => serve(),
        Some("check") => check(),
        Some("render") => render_cmd(&args[1..]),
        Some("healthcheck") => healthcheck(),
        Some("-h" | "--help" | "help") => {
            print!("{USAGE}");
            Ok(())
        }
        Some("-V" | "--version" | "version") => {
            println!("contact {}", VERSION);
            Ok(())
        }
        Some(other) => Err(format!("commande inconnue : {other}\n\n{USAGE}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("erreur : {e}");
            ExitCode::FAILURE
        }
    }
}

fn load_forms(settings: &Settings, mode: Mode) -> Result<Forms, String> {
    forms::load(&settings.forms_path, settings.forms_path_explicit, &settings.form_defaults, mode)
}

fn runtime() -> Result<tokio::runtime::Runtime, String> {
    // Un seul thread suffit largement pour quelques requêtes par heure.
    tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())
}

fn serve() -> Result<(), String> {
    let settings = Settings::from_env(&ProcessEnv)?;
    let smtp = SmtpSettings::from_env(&ProcessEnv)?;
    let forms = load_forms(&settings, Mode::Serve)?;
    let signer = settings.secret.clone().map_or_else(Signer::random, Signer::new);
    let names: Vec<_> = forms.keys().cloned().collect();

    runtime()?.block_on(async {
        // Le pool SMTP démarre une tâche tokio : à créer dans le runtime.
        let mailer = SmtpMailer::new(&smtp)?;
        match mailer.test_connection().await {
            Ok(true) => eprintln!("SMTP : connexion à {} réussie", smtp.host),
            Ok(false) | Err(_) => eprintln!("avertissement : connexion SMTP à {} impossible pour l'instant", smtp.host),
        }
        let service = Arc::new(ContactService::new(forms, smtp.from.clone(), signer, mailer, SystemClock));
        spawn_purge(service.clone());

        let config = HttpConfig {
            base_path: settings.base_path.clone(),
            max_body: settings.max_body,
            trust_proxy: settings.trust_proxy,
        };
        let app = http::router(service, &config);
        let listener = tokio::net::TcpListener::bind(settings.listen)
            .await
            .map_err(|e| format!("écoute sur {} : {e}", settings.listen))?;
        eprintln!(
            "contact {} à l'écoute sur {} — formulaires : {} (sous {})",
            VERSION,
            settings.listen,
            names.join(", "),
            settings.base_path
        );
        axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>())
            .with_graceful_shutdown(shutdown_signal())
            .await
            .map_err(|e| e.to_string())
    })
}

fn spawn_purge<M: contact::mail::MailSender>(service: Arc<ContactService<M, SystemClock>>) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(PURGE_INTERVAL);
        loop {
            interval.tick().await;
            service.purge_expired();
        }
    });
}

async fn shutdown_signal() {
    let ctrl_c = tokio::signal::ctrl_c();
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut term) => {
                tokio::select! {
                    _ = ctrl_c => {},
                    _ = term.recv() => {},
                }
            }
            Err(_) => {
                let _ = ctrl_c.await;
            }
        }
    }
    #[cfg(not(unix))]
    let _ = ctrl_c.await;
    eprintln!("arrêt demandé");
}

fn check() -> Result<(), String> {
    let settings = Settings::from_env(&ProcessEnv)?;
    let forms = load_forms(&settings, Mode::Serve)?;
    for (id, form) in &forms {
        let to: Vec<_> = form.recipients.iter().map(ToString::to_string).collect();
        println!("formulaire « {id} » : {} champ(s), vers {}", form.fields().len(), to.join(", "));
    }
    let smtp = SmtpSettings::from_env(&ProcessEnv)?;
    let result = runtime()?.block_on(async { SmtpMailer::new(&smtp)?.test_connection().await });
    match result {
        Ok(true) => {
            println!("SMTP : connexion à {}:{} réussie", smtp.host, smtp.port);
            Ok(())
        }
        Ok(false) => Err(format!("SMTP : {}:{} ne répond pas correctement", smtp.host, smtp.port)),
        Err(e) => Err(format!("SMTP : {e}")),
    }
}

fn render_cmd(args: &[String]) -> Result<(), String> {
    let settings = Settings::from_env(&ProcessEnv)?;
    let mut form_id = DEFAULT_FORM_ID.to_string();
    let mut base = settings.base_path.clone();
    let mut with_style = true;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--base" => base = it.next().ok_or("--base attend un chemin")?.clone(),
            "--no-style" => with_style = false,
            a if a.starts_with('-') => return Err(format!("option inconnue : {a}")),
            a => form_id = a.to_string(),
        }
    }
    let forms = load_forms(&settings, Mode::Render)?;
    let form = forms.get(&form_id).ok_or_else(|| format!("formulaire inconnu : {form_id}"))?;
    print!("{}", render::render(&form_id, form, &base, with_style));
    Ok(())
}

/// Client HTTP minimal (l'image `scratch` n'a ni curl ni wget).
fn healthcheck() -> Result<(), String> {
    use std::io::{Read, Write};
    let settings = Settings::from_env(&ProcessEnv)?;
    let mut addr = settings.listen;
    if addr.ip().is_unspecified() {
        addr.set_ip(if addr.is_ipv4() { [127, 0, 0, 1].into() } else { std::net::Ipv6Addr::LOCALHOST.into() });
    }
    let timeout = Duration::from_secs(3);
    let mut stream = std::net::TcpStream::connect_timeout(&addr, timeout).map_err(|e| e.to_string())?;
    stream.set_read_timeout(Some(timeout)).map_err(|e| e.to_string())?;
    stream
        .write_all(b"GET /healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .map_err(|e| e.to_string())?;
    let mut response = String::new();
    stream.read_to_string(&mut response).map_err(|e| e.to_string())?;
    if response.starts_with("HTTP/1.1 200") { Ok(()) } else { Err("réponse inattendue de /healthz".into()) }
}
