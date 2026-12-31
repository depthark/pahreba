//! Every text of the window program, in the three languages of Vatra.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Sk,
    Cs,
}

impl Lang {
    /// From a tag such as `sk-SK` or `cs_CZ.UTF-8`. English for anything else.
    #[must_use]
    pub fn from_tag(tag: &str) -> Self {
        match tag.split(['-', '_', '.']).next().unwrap_or_default().to_ascii_lowercase().as_str() {
            "sk" => Self::Sk,
            "cs" => Self::Cs,
            _ => Self::En,
        }
    }

    #[must_use]
    pub fn tag(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Sk => "sk",
            Self::Cs => "cs",
        }
    }
}

macro_rules! texts {
    ($($field:ident: $en:literal, $sk:literal, $cs:literal;)*) => {
        pub struct Texts {
            $(pub $field: &'static str,)*
        }

        #[must_use]
        pub fn texts(lang: Lang) -> Texts {
            match lang {
                Lang::En => Texts { $($field: $en,)* },
                Lang::Sk => Texts { $($field: $sk,)* },
                Lang::Cs => Texts { $($field: $cs,)* },
            }
        }
    };
}

texts! {
    open: "Open Vatra", "Otvoriť Vatru", "Otevřít Vatru";
    new_session: "New session", "Nová relácia", "Nová relace";
    waiting: "Sessions that wait", "Relácie, ktoré čakajú", "Relace, které čekají";
    none_waiting: "No session waits", "Žiadna relácia nečaká", "Žádná relace nečeká";
    quit: "Quit Vatra", "Ukončiť Vatru", "Ukončit Vatru";
    sessions_menu: "Sessions", "Relácie", "Relace";
    edit: "Edit", "Úpravy", "Úpravy";
    undo: "Undo", "Späť", "Zpět";
    redo: "Redo", "Znova", "Znovu";
    cut: "Cut", "Vystrihnúť", "Vyjmout";
    copy: "Copy", "Kopírovať", "Kopírovat";
    paste: "Paste", "Vložiť", "Vložit";
    select_all: "Select all", "Vybrať všetko", "Vybrat vše";
    window: "Window", "Okno", "Okno";
    minimize: "Minimize", "Minimalizovať", "Minimalizovat";
    zoom: "Zoom", "Zväčšiť", "Zvětšit";
    close_window: "Close window", "Zavrieť okno", "Zavřít okno";
    about: "About Vatra", "O programe Vatra", "O programu Vatra";
    view: "View", "Zobrazenie", "Zobrazení";
    zoom_in: "Zoom in", "Priblížiť", "Přiblížit";
    zoom_out: "Zoom out", "Oddialiť", "Oddálit";
    actual_size: "Actual size", "Skutočná veľkosť", "Skutečná velikost";
    hide: "Hide Vatra", "Skryť Vatru", "Skrýt Vatru";
    hide_others: "Hide others", "Skryť ostatné", "Skrýt ostatní";
    show_all: "Show all", "Zobraziť všetko", "Zobrazit vše";
    waits: "waits for your decision", "čaká na vaše rozhodnutie", "čeká na vaše rozhodnutí";
    starting: "Starting Vatra…", "Spúšťa sa Vatra…", "Spouští se Vatra…";
    problem_title: "Vatra cannot show the app", "Vatra nevie zobraziť aplikáciu", "Vatra nemůže zobrazit aplikaci";
    missing: "The program \"vatra\" was not found. Install Vatra so that \"vatra\" is on your PATH, or put it next to this program. Then try again.",
        "Program „vatra“ sa nenašiel. Nainštalujte Vatru tak, aby bol „vatra“ v premennej PATH, alebo ho dajte vedľa tohto programu. Potom to skúste znova.",
        "Program „vatra“ nebyl nalezen. Nainstalujte Vatru tak, aby byl „vatra“ v proměnné PATH, nebo ho dejte vedle tohoto programu. Potom to zkuste znovu.";
    failed: "The program \"vatra\" did not give the address of the app. Run \"vatra app --no-browser\" in a terminal to see why. A \"vatra\" that was built without the app must be built again: bun install, bun run build, then install Vatra again.",
        "Program „vatra“ neposlal adresu aplikácie. Dôvod uvidíte po spustení „vatra app --no-browser“ v termináli. „vatra“ zostavená bez aplikácie sa musí zostaviť znova: bun install, bun run build a potom Vatru znova nainštalujte.",
        "Program „vatra“ neposlal adresu aplikace. Důvod uvidíte po spuštění „vatra app --no-browser“ v terminálu. „vatra“ sestavená bez aplikace se musí sestavit znovu: bun install, bun run build a potom Vatru znovu nainstalujte.";
    said: "It said:", "Odpovedala:", "Odpověděla:";
    retry: "Try again", "Skúsiť znova", "Zkusit znovu";
    ask_title: "Open in your browser?", "Otvoriť v prehliadači?", "Otevřít v prohlížeči?";
    ask_body: "The page wants to open this address outside Vatra. Open it only if you meant to.",
        "Stránka chce otvoriť túto adresu mimo Vatry. Otvorte ju, len ak ste to chceli.",
        "Stránka chce otevřít tuto adresu mimo Vatru. Otevřete ji, jen pokud jste to chtěli.";
    ask_open: "Open", "Otvoriť", "Otevřít";
    ask_cancel: "Cancel", "Zrušiť", "Zrušit";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_language_follows_the_system_tag() {
        for (tag, lang) in
            [("sk-SK", Lang::Sk), ("cs_CZ.UTF-8", Lang::Cs), ("CS", Lang::Cs), ("de-DE", Lang::En), ("", Lang::En)]
        {
            assert_eq!(Lang::from_tag(tag), lang, "{tag}");
            assert_eq!(Lang::from_tag(lang.tag()), lang);
        }
    }

    #[test]
    fn every_language_says_its_own_words() {
        let [en, sk, cs] = [Lang::En, Lang::Sk, Lang::Cs].map(texts);
        assert_ne!(en.quit, sk.quit);
        assert_ne!(sk.quit, cs.quit);
        for text in [en.missing, sk.missing, cs.missing, en.failed, sk.failed, cs.failed] {
            assert!(text.contains("vatra"));
        }
    }
}
