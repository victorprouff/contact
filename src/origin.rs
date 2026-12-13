//! Vérification de l'origine d'un envoi (protection CSRF / formulaires
//! hébergés ailleurs).

/// Vérifie `Origin` (envoyé par tous les navigateurs récents sur un POST),
/// à défaut `Referer`. Sans l'un ni l'autre, on refuse.
/// `allowed` contient des origines normalisées (minuscules, sans `/` final).
pub fn is_allowed(allowed: &[String], origin: Option<&str>, referer: Option<&str>) -> bool {
    let matches = |o: &str| {
        let o = o.trim().trim_end_matches('/');
        allowed.iter().any(|a| a.eq_ignore_ascii_case(o))
    };
    match (origin, referer) {
        (Some(origin), _) => matches(origin),
        (None, Some(referer)) => origin_of(referer).is_some_and(matches),
        (None, None) => false,
    }
}

/// `https://exemple.fr:8443/page?x` → `https://exemple.fr:8443`.
fn origin_of(url: &str) -> Option<&str> {
    let start = url.find("://")? + 3;
    let end = url[start..].find(['/', '?', '#']).map_or(url.len(), |i| start + i);
    Some(&url[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allowed() -> Vec<String> {
        vec!["https://exemple.fr".into()]
    }

    #[test]
    fn origin_header() {
        assert!(is_allowed(&allowed(), Some("https://exemple.fr"), None));
        assert!(is_allowed(&allowed(), Some("https://EXEMPLE.fr/"), None));
        assert!(!is_allowed(&allowed(), Some("https://exemple.fr.evil.com"), None));
        assert!(!is_allowed(&allowed(), Some("http://exemple.fr"), None));
        assert!(!is_allowed(&allowed(), Some("null"), None));
        // `Origin` prime sur `Referer`.
        assert!(!is_allowed(&allowed(), Some("https://evil.com"), Some("https://exemple.fr/")));
    }

    #[test]
    fn referer_fallback() {
        assert!(is_allowed(&allowed(), None, Some("https://exemple.fr/contact/?a=1")));
        assert!(is_allowed(&allowed(), None, Some("https://exemple.fr")));
        assert!(!is_allowed(&allowed(), None, Some("https://exemple.fr.evil.com/")));
        assert!(!is_allowed(&allowed(), None, Some("https://exemple.fr@evil.com/")));
        assert!(!is_allowed(&allowed(), None, Some("pas une url")));
        assert!(!is_allowed(&allowed(), None, None));
    }
}
