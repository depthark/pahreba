//! Our own page inside the window: while starting, and when the app cannot be shown. No script.

use crate::{link::Failure, text};

pub const CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'";
pub const STARTING: &str = "stayput-page://localhost/starting";
pub const PROBLEM: &str = "stayput-page://localhost/problem";
pub const RETRY: &str = "/retry";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    Missing,
    Failed(Failure),
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// `None` is the page shown while `stayput` starts.
#[must_use]
pub fn html(problem: Option<&Problem>) -> String {
    let body = match problem {
        None => format!("<p role=\"status\">{}</p>", escape(text::STARTING)),
        Some(problem) => {
            let (advice, said) = match problem {
                Problem::Missing => (text::MISSING, ""),
                Problem::Failed(Failure::NoAnswer) => (text::FAILED, ""),
                Problem::Failed(Failure::Refused(said)) => (text::FAILED, said.as_str()),
            };
            let said = match said {
                "" => String::new(),
                said => format!("<p>{}</p><blockquote>{}</blockquote>", escape(text::SAID), escape(said)),
            };
            format!(
                "<h1>{}</h1><p>{}</p>{said}<p><a href=\"{RETRY}\">{}</a></p>",
                escape(text::PROBLEM_TITLE),
                escape(advice),
                escape(text::RETRY)
            )
        }
    };
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Stayput</title><style>\
         :root{{color-scheme:light dark}}body{{font:1rem/1.5 system-ui,sans-serif;margin:0}}\
         main{{max-width:36rem;margin:3rem auto;padding:0 1.5rem}}blockquote{{margin:0 0 1rem;\
         padding-left:1rem;border-left:3px solid}}</style></head><body><main>{body}</main></body></html>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn foreign_words_cannot_become_markup() {
        let problem = Problem::Failed(Failure::Refused("<a href=\"https://x\">&</a>".into()));
        let page = html(Some(&problem));
        assert!(page.contains("&lt;a href=&quot;https://x&quot;&gt;&amp;&lt;/a&gt;"), "{page}");
        assert_eq!(page.matches("<a ").count(), 1, "only our own link");
    }

    #[test]
    fn the_page_has_a_language_a_heading_and_no_script() {
        let page = html(Some(&Problem::Missing));
        assert!(page.contains("<html lang=\"en\">") && page.contains("<h1>") && page.contains("<main>"));
        assert!(!page.contains("<script"));
        assert!(html(None).contains("role=\"status\""));
    }
}
