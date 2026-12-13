//! Génération du HTML d'un formulaire (`contact render <form>`), pour les
//! sites qui n'utilisent pas le module Hugo.
//!
//! Le balisage est identique à celui du partial Hugo
//! (`hugo/layouts/_partials/contact-form.html`), à l'espacement près ;
//! `tests/hugo_parity.sh` le vérifie. L'échappement suit celui de Go
//! (`html/template`) pour que les deux sorties soient comparables.

use crate::forms::{Field, FieldType, Form, TOKEN_FIELD};

/// Récupère le jeton au chargement. Facultatif : sans JS, le formulaire
/// fonctionne quand même (sauf si `token = "required"`).
pub const TOKEN_SCRIPT: &str = r#"<script>(function(){document.querySelectorAll("form[data-contact-token]").forEach(function(f){if(f.dataset.contactReady)return;f.dataset.contactReady="1";fetch(f.dataset.contactToken,{credentials:"same-origin"}).then(function(r){return r.ok?r.json():null}).then(function(d){if(d&&d.token)f.elements["_token"].value=d.token}).catch(function(){})})})();</script>"#;

/// Style par défaut (formulaire centré). Même fichier que celui servi par le
/// module Hugo (`hugo/assets/contact-form.css`). Sélecteurs en `:where()` :
/// spécificité nulle, n'importe quelle règle du site l'emporte.
pub const FORM_STYLE: &str = include_str!("../hugo/assets/contact-form.css");

const HONEYPOT_STYLE: &str = "position:absolute;left:-10000px;width:1px;height:1px;overflow:hidden";

/// Échappement HTML, aligné sur `html/template` de Go.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&#34;"),
            '\'' => out.push_str("&#39;"),
            '+' => out.push_str("&#43;"),
            '\0' => out.push('\u{FFFD}'),
            _ => out.push(c),
        }
    }
    out
}

/// `with_style` : précède le formulaire du style par défaut ([`FORM_STYLE`]).
pub fn render(form_id: &str, form: &Form, base_path: &str, with_style: bool) -> String {
    let action = escape(&format!("{}/{}", base_path.trim_end_matches('/'), form_id));
    let mut html = if with_style { format!("<style>{FORM_STYLE}</style>\n") } else { String::new() };
    html.push_str(&format!(
        "<form class=\"contact-form\" method=\"post\" action=\"{action}\" data-contact-token=\"{action}/token\">\n"
    ));
    for field in form.fields() {
        html.push_str(&render_field(form_id, field));
    }
    html.push_str(&render_honeypot(form_id, &form.honeypot));
    html.push_str(&format!("<input type=\"hidden\" name=\"{TOKEN_FIELD}\" value=\"\">\n"));
    html.push_str(&format!(
        "<p class=\"contact-submit\"><button type=\"submit\">{}</button></p>\n</form>\n",
        escape(form.submit_label.as_deref().unwrap_or("Envoyer"))
    ));
    html.push_str(TOKEN_SCRIPT);
    html.push('\n');
    html
}

fn render_field(form_id: &str, f: &Field) -> String {
    let id = escape(&format!("contact-{form_id}-{}", f.name));
    let name = escape(&f.name);
    let label = format!("<label for=\"{id}\">{}</label>", escape(f.label()));
    let required = if f.required { " required" } else { "" };
    let placeholder = f.placeholder.as_deref().map(|p| format!(" placeholder=\"{}\"", escape(p))).unwrap_or_default();
    let maxlength = f.max_length();

    let control = match f.kind {
        FieldType::Textarea => format!(
            "{label}\n<textarea id=\"{id}\" name=\"{name}\" rows=\"8\" maxlength=\"{maxlength}\"{required}{placeholder}></textarea>"
        ),
        FieldType::Select => {
            let options: String =
                f.options.iter().map(|o| format!("<option value=\"{0}\">{0}</option>\n", escape(o))).collect();
            format!(
                "{label}\n<select id=\"{id}\" name=\"{name}\"{required}>\n<option value=\"\">—</option>\n{options}</select>"
            )
        }
        FieldType::Checkbox => {
            format!("<input type=\"checkbox\" id=\"{id}\" name=\"{name}\" value=\"on\"{required}>\n{label}")
        }
        FieldType::Text | FieldType::Email | FieldType::Tel | FieldType::Url => format!(
            "{label}\n<input type=\"{}\" id=\"{id}\" name=\"{name}\" maxlength=\"{maxlength}\"{required}{placeholder}>",
            input_type(f.kind)
        ),
    };
    format!("<p class=\"contact-field contact-field-{name}\">\n{control}\n</p>\n")
}

fn input_type(kind: FieldType) -> &'static str {
    match kind {
        FieldType::Email => "email",
        FieldType::Tel => "tel",
        FieldType::Url => "url",
        _ => "text",
    }
}

fn render_honeypot(form_id: &str, honeypot: &str) -> String {
    let id = escape(&format!("contact-{form_id}-{honeypot}"));
    format!(
        "<p class=\"contact-hp\" aria-hidden=\"true\" style=\"{HONEYPOT_STYLE}\">\n\
         <label for=\"{id}\">Ne pas remplir ce champ</label>\n\
         <input type=\"text\" id=\"{id}\" name=\"{}\" tabindex=\"-1\" autocomplete=\"off\">\n</p>\n",
        escape(honeypot)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{self, FormDefaults, Mode};

    fn render_config(text: &str) -> String {
        let forms = forms::resolve(forms::parse(text).unwrap(), &FormDefaults::default(), Mode::Render).unwrap();
        let (id, form) = forms.iter().next().unwrap();
        render(id, form, "/api/contact/", false)
    }

    #[test]
    fn style_precedes_the_form_only_when_asked() {
        let forms = forms::resolve(forms::parse("[main]").unwrap(), &FormDefaults::default(), Mode::Render).unwrap();
        let form = &forms["main"];
        let styled = render("main", form, "/api/contact", true);
        assert!(styled.starts_with(&format!("<style>{FORM_STYLE}</style>\n<form ")));
        assert!(FORM_STYLE.contains(":where(.contact-form)"));
        assert!(!render("main", form, "/api/contact", false).contains("<style>"));
    }

    #[test]
    fn default_form() {
        let html = render_config("[main]");
        assert!(html.starts_with(
            r#"<form class="contact-form" method="post" action="/api/contact/main" data-contact-token="/api/contact/main/token">"#
        ));
        assert!(html.contains(r#"<input type="email" id="contact-main-email" name="email" maxlength="254" required>"#));
        assert!(html.contains(
            r#"<textarea id="contact-main-message" name="message" rows="8" maxlength="5000" required></textarea>"#
        ));
        assert!(html.contains(r#"name="website" tabindex="-1""#));
        assert!(html.contains(r#"<input type="hidden" name="_token" value="">"#));
        assert!(html.contains("<button type=\"submit\">Envoyer</button>"));
        assert!(html.contains(TOKEN_SCRIPT));
    }

    #[test]
    fn all_field_types() {
        let html = render_config(
            r#"
            [f]
            [[f.fields]]
            name = "budget"
            type = "select"
            options = ["< 1k", "1k+"]
            [[f.fields]]
            name = "rgpd"
            type = "checkbox"
            label = "J'accepte"
            required = true
            [[f.fields]]
            name = "tel"
            type = "tel"
            placeholder = "06…"
            "#,
        );
        assert!(html.contains(r#"<option value="&lt; 1k">&lt; 1k</option>"#), "{html}");
        assert!(html.contains(r#"<option value="1k&#43;">1k&#43;</option>"#), "{html}");
        assert!(html.contains(r#"<input type="checkbox" id="contact-f-rgpd" name="rgpd" value="on" required>"#));
        assert!(html.contains("J&#39;accepte"));
        assert!(html.contains(r#"<input type="tel" id="contact-f-tel" name="tel" maxlength="200" placeholder="06…">"#));
    }

    #[test]
    fn escapes_user_supplied_text() {
        let html = render_config("[main]\nsubmit_label = \"<b>\\\"Go\\\"</b>\"");
        assert!(html.contains("&lt;b&gt;&#34;Go&#34;&lt;/b&gt;"));
        assert!(!html.contains("<b>"));
    }
}
