//! Every text of the window program, in the three languages of Pahreba.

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
    open: "Open Pahreba", "Otvoriť Pahrebu", "Otevřít Pahrebu";
    new_session: "New session", "Nová relácia", "Nová relace";
    waiting: "Sessions that wait", "Relácie, ktoré čakajú", "Relace, které čekají";
    none_waiting: "No session waits", "Žiadna relácia nečaká", "Žádná relace nečeká";
    quit: "Quit Pahreba", "Ukončiť Pahrebu", "Ukončit Pahrebu";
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
    about: "About Pahreba", "O programe Pahreba", "O programu Pahreba";
    view: "View", "Zobrazenie", "Zobrazení";
    zoom_in: "Zoom in", "Priblížiť", "Přiblížit";
    zoom_out: "Zoom out", "Oddialiť", "Oddálit";
    actual_size: "Actual size", "Skutočná veľkosť", "Skutečná velikost";
    hide: "Hide Pahreba", "Skryť Pahrebu", "Skrýt Pahrebu";
    hide_others: "Hide others", "Skryť ostatné", "Skrýt ostatní";
    show_all: "Show all", "Zobraziť všetko", "Zobrazit vše";
    waits: "waits for your decision", "čaká na vaše rozhodnutie", "čeká na vaše rozhodnutí";
    starting: "Starting Pahreba…", "Spúšťa sa Pahreba…", "Spouští se Pahreba…";
    problem_title: "Pahreba cannot show the app", "Pahreba nevie zobraziť aplikáciu", "Pahreba nemůže zobrazit aplikaci";
    missing: "The program \"pahreba\" was not found. Install Pahreba so that \"pahreba\" is on your PATH, or put it next to this program. Then try again.",
        "Program „pahreba“ sa nenašiel. Nainštalujte Pahrebu tak, aby bol „pahreba“ v premennej PATH, alebo ho dajte vedľa tohto programu. Potom to skúste znova.",
        "Program „pahreba“ nebyl nalezen. Nainstalujte Pahrebu tak, aby byl „pahreba“ v proměnné PATH, nebo ho dejte vedle tohoto programu. Potom to zkuste znovu.";
    failed: "The program \"pahreba\" did not give the address of the app. Run \"pahreba app --no-browser\" in a terminal to see why. A \"pahreba\" that was built without the app must be built again: bun install, bun run build, then install Pahreba again.",
        "Program „pahreba“ neposlal adresu aplikácie. Dôvod uvidíte po spustení „pahreba app --no-browser“ v termináli. „pahreba“ zostavená bez aplikácie sa musí zostaviť znova: bun install, bun run build a potom Pahrebu znova nainštalujte.",
        "Program „pahreba“ neposlal adresu aplikace. Důvod uvidíte po spuštění „pahreba app --no-browser“ v terminálu. „pahreba“ sestavená bez aplikace se musí sestavit znovu: bun install, bun run build a potom Pahrebu znovu nainstalujte.";
    said: "It said:", "Odpovedala:", "Odpověděla:";
    retry: "Try again", "Skúsiť znova", "Zkusit znovu";
    ask_title: "Open in your browser?", "Otvoriť v prehliadači?", "Otevřít v prohlížeči?";
    ask_body: "The page wants to open this address outside Pahreba. Open it only if you meant to.",
        "Stránka chce otvoriť túto adresu mimo Pahreby. Otvorte ju, len ak ste to chceli.",
        "Stránka chce otevřít tuto adresu mimo Pahrebu. Otevřete ji, jen pokud jste to chtěli.";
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
            assert!(text.contains("pahreba"));
        }
    }
}
