//! Which address may load in the window. Everything else is refused.

use tauri::Url;

/// Scheme of our own page, used while starting and when something is missing.
pub const OWN_SCHEME: &str = "stayput-page";
const MAX_LINK: usize = 2000;
const SHOWN: usize = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Load,
    /// A link to the web: the person is asked whether to open it in the normal browser.
    AskBrowser,
    Block,
}

/// Our own page. Windows shows a custom scheme as `http://<scheme>.localhost`.
#[must_use]
pub fn is_own_page(url: &Url) -> bool {
    let windows = cfg!(windows) && url.scheme() == "http" && url.host_str() == Some("stayput-page.localhost");
    windows || (url.scheme() == OWN_SCHEME && url.host_str() == Some("localhost"))
}

fn plain(url: &Url) -> bool {
    url.username().is_empty() && url.password().is_none()
}

/// The link that `stayput app` prints: the gateway on this computer with a one-time code.
#[must_use]
pub fn gateway_link(text: &str) -> Option<Url> {
    let url = Url::parse(text).ok()?;
    let code = url.fragment()?.strip_prefix("pair=")?;
    let ours = url.scheme() == "http"
        && url.host_str() == Some("127.0.0.1")
        && url.port().is_some_and(|port| port != 0)
        && plain(&url)
        && url.path() == "/"
        && url.query().is_none()
        && !code.is_empty()
        && code.chars().all(|c| c.is_ascii_alphanumeric());
    ours.then_some(url)
}

/// What the question about a web link shows: the host first, then the address, cut when long. A parsed
/// address is plain ASCII, so it cannot hide or reorder anything.
#[must_use]
pub fn shown(url: &Url) -> String {
    let full = url.as_str();
    let cut = if full.len() > SHOWN { format!("{}…", &full[..SHOWN]) } else { full.to_owned() };
    format!("{}\n{cut}", url.host_str().unwrap_or_default())
}

/// `gateway` is the link in use, if there is one.
#[must_use]
pub fn decide(url: &Url, gateway: Option<&Url>) -> Decision {
    if is_own_page(url) {
        return Decision::Load;
    }
    // The scheme is compared too: a `blob:` address has the origin of the page that made it.
    if gateway.is_some_and(|ours| url.scheme() == ours.scheme() && url.origin() == ours.origin() && plain(url)) {
        return Decision::Load;
    }
    let web = matches!(url.scheme(), "http" | "https");
    if web && url.host_str().is_some() && plain(url) && url.as_str().len() <= MAX_LINK {
        return Decision::AskBrowser;
    }
    Decision::Block
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed step must fail the test")]
mod tests {
    use super::*;

    fn decided(url: &str) -> Decision {
        let gateway = gateway_link("http://127.0.0.1:4600/#pair=ab12").unwrap();
        decide(&Url::parse(url).unwrap(), Some(&gateway))
    }

    #[test]
    fn only_the_gateway_and_our_page_load() {
        for url in ["http://127.0.0.1:4600/", "http://127.0.0.1:4600/#pair=x", "stayput-page://localhost/starting"] {
            assert_eq!(decided(url), Decision::Load, "{url}");
        }
    }

    #[test]
    fn web_links_are_asked_about() {
        for url in [
            "https://example.com/a?b",
            "http://127.0.0.1:4601/",
            "http://localhost:4600/",
            "https://127.0.0.1:4600/",
            "http://127.0.0.1.example.com:4600/",
        ] {
            assert_eq!(decided(url), Decision::AskBrowser, "{url}");
        }
    }

    #[test]
    fn everything_else_is_blocked() {
        let long = format!("https://example.com/{}", "a".repeat(MAX_LINK));
        for url in [
            "file:///etc/passwd",
            "data:text/html,x",
            "javascript:alert(1)",
            "about:blank",
            "tauri://localhost/",
            "ipc://localhost/x",
            "stayput-page://elsewhere/",
            "mailto:a@b.c",
            "ssh://host",
            "blob:http://127.0.0.1:4600/1",
            "http://user@127.0.0.1:4600/",
            "https://a:b@example.com/",
            long.as_str(),
        ] {
            assert_eq!(decided(url), Decision::Block, "{url}");
        }
    }

    #[test]
    fn the_question_names_the_host_and_cuts_a_long_address() {
        let url = Url::parse(&format!("https://exámple.com/\u{202e}{}", "a".repeat(900))).unwrap();
        let text = shown(&url);
        assert!(text.is_ascii() || text.ends_with('…'), "{text}");
        assert!(text.starts_with("xn--") && text.len() < 450, "{text}");
    }

    #[test]
    fn without_a_gateway_no_local_address_loads() {
        let url = Url::parse("http://127.0.0.1:4600/").unwrap();
        assert_eq!(decide(&url, None), Decision::AskBrowser);
    }

    #[test]
    fn a_link_must_be_the_local_gateway_with_a_code() {
        assert!(gateway_link("http://127.0.0.1:4600/#pair=00ff").is_some());
        for bad in [
            "https://127.0.0.1:4600/#pair=1",
            "http://example.com:4600/#pair=1",
            "http://localhost:4600/#pair=1",
            "http://127.0.0.1/#pair=1",
            "http://a@127.0.0.1:4600/#pair=1",
            "http://127.0.0.1:4600/x#pair=1",
            "http://127.0.0.1:4600/?q#pair=1",
            "http://127.0.0.1:4600/",
            "http://127.0.0.1:4600/#pair=",
            "http://127.0.0.1:4600/#pair=a&b",
        ] {
            assert_eq!(gateway_link(bad), None, "{bad}");
        }
    }
}
