//! Every value here is invented and put together at run time, so that no scanner takes this file
//! for a leak.

use super::{scan_secrets, user_urls};

/// A value of `length` letters and digits that looks random.
fn fake(length: usize) -> String {
    b"q7Rk2mXv9TzL4bHn8WcJ3sPdYf6GaE5u".iter().cycle().take(length).map(|byte| char::from(*byte)).collect()
}

fn upper(length: usize) -> String {
    fake(length).to_ascii_uppercase()
}

fn hits(text: &str) -> Vec<&str> {
    scan_secrets(text).into_iter().map(|range| &text[range]).collect()
}

fn finds(text: &str, secret: &str) {
    let found = hits(text);
    assert!(found.iter().any(|hit| hit.contains(secret)), "missed {secret:?} in {text:?}: {found:?}");
}

fn join(parts: &[&str]) -> String {
    parts.concat()
}

#[test]
fn token_shapes() {
    for token in [
        join(&["AK", "IA", &upper(16)]),
        join(&["AS", "IA", &upper(16)]),
        join(&["gh", "p_", &fake(36)]),
        join(&["gh", "s_", &fake(40)]),
        join(&["github", "_pat_", &fake(22), "_", &fake(59)]),
        join(&["gl", "pat-", &fake(20)]),
        join(&["xo", "xb-", "1234567890-", &fake(24)]),
        join(&["xa", "pp-", "1-", &fake(30)]),
        join(&["AI", "za", &fake(35)]),
        join(&["GOC", "SPX-", &fake(28)]),
        join(&["sk", "_live_", &fake(24)]),
        join(&["rk", "_test_", &fake(24)]),
        join(&["wh", "sec_", &fake(32)]),
        join(&["sk", "-ant-api03-", &fake(80)]),
        join(&["sk", "-proj-", &fake(60)]),
        join(&["sk", "-", &fake(48)]),
        join(&["np", "m_", &fake(36)]),
        join(&["h", "f_", &fake(34)]),
        join(&["ey", "J", &fake(20), ".ey", "J", &fake(30), ".", &fake(43)]),
        join(&["ya", "29.", &fake(60)]),
    ] {
        for text in
            [token.clone(), format!("key is {token}."), format!("\"{token}\""), format!("{{\"a\":\"x\\n{token}\"}}")]
        {
            finds(&text, &token);
        }
    }
}

#[test]
fn private_key_blocks() {
    for kind in ["", "RSA ", "OPENSSH ", "EC ", "ENCRYPTED "] {
        let block = join(&[
            "-----BEGIN ",
            kind,
            "PRIVATE",
            " KEY-----\n",
            &fake(64),
            "\n",
            &fake(64),
            "\n-----END ",
            kind,
            "PRIVATE KEY-----",
        ]);
        let text = format!("before\n{block}\nafter");
        assert_eq!(hits(&text), [block.as_str()]);
        // In a JSON string, and cut off before its end.
        finds(&text.replace('\n', "\\n"), &fake(64));
        finds(&text[..text.len() - 40], &fake(64));
    }
    let pgp =
        join(&["-----BEGIN PGP PRIVATE", " KEY BLOCK-----\n\n", &fake(64), "\n-----END PGP PRIVATE KEY BLOCK-----"]);
    assert_eq!(hits(&pgp), [pgp.as_str()]);
}

#[test]
fn headers_assignments_and_addresses() {
    let value = fake(24);
    for text in [
        join(&["Authorization: Bearer ", &value]),
        join(&["\"authorization\": \"Bearer ", &value, "\""]),
        join(&["Authorization: Basic ", &value]),
        join(&["curl -H 'Bearer ", &value, "'"]),
        join(&["pass", "word=", &value]),
        join(&["PASS", "WORD: '", &value, "'"]),
        join(&["db_pass", "wd = \"", &value, "\""]),
        join(&["export API_TO", "KEN=", &value]),
        join(&["\"client_sec", "ret\": \"", &value, "\""]),
        join(&["AWS_SECRET_ACCESS_", "KEY=", &value, "/", &fake(12)]),
        join(&["apiK", "ey => '", &value, "'"]),
        join(&["?access_to", "ken=", &value, "&x=1"]),
        join(&["--pass", "word ", &value]),
        join(&["{\\\"to", "ken\\\": \\\"", &value, "\\\"}"]),
        join(&["postgres://admin:", &value, "@db.internal:5432/app"]),
        join(&["https://x:", &value, "@host.example/a"]),
        join(&["https://hooks.slack.com/", "services/T00000000/B00000000/", &value]),
    ] {
        finds(&text, &value);
    }
    finds(&join(&["pass", "word: \"Summer", "2024!\""]), "Summer");
    // In the style of `.env` files the value may hold punctuation that ends a value in code.
    let punctuated = join(&["Ab(3&x;9)", &fake(8), "[!]"]);
    finds(&join(&["DB_PASS", "WORD=", &punctuated]), &punctuated);
    finds(&join(&["SECRET_KEY_", "BASE=", &value]), &value);
    finds(&join(&["AccountName=a;Account", "Key=", &value, "==;Suffix=x"]), &value);
}

#[test]
fn harmless_text_passes() {
    let digest = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";
    let base64 = fake(400);
    let placeholder = join(&["AK", "IAIOSFODNN7", "EXAMPLE"]);
    for text in [
        format!("checksum = \"{digest}\""),
        format!("\"integrity\": \"sha512-{}+{}==\"", fake(40), fake(40)),
        format!("src=\"data:image/png;base64,iVBORw0KGgo{base64}/{base64}==\""),
        "id: 550e8400-e29b-41d4-a716-446655440000".to_owned(),
        "token = \"550e8400-e29b-41d4-a716-446655440000\"".to_owned(),
        format!("commit {digest}"),
        placeholder,
        join(&["sk", "-ant-", "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"]),
        join(&["gh", "p_", "your_token_goes_here_your_token_here"]),
        "password = getPassword()".to_owned(),
        "const token = response.access_token;".to_owned(),
        "secret: process.env.CLIENT_SECRET_V2".to_owned(),
        "api_key = os.environ[\"API_KEY\"]".to_owned(),
        "token: CancellationToken,".to_owned(),
        "apiKey: process.env.AI_GATEWAY_API_KEY_V2!,".to_owned(),
        "if (!options.apiKey?.trim()) {}".to_owned(),
        "clientSecret: !!g?.clientSecret2".to_owned(),
        "Authorization: Bearer test-key".to_owned(),
        "System.Core, PublicKeyToken=b77a5c561934e089".to_owned(),
        "postgres://postgres:postgres@localhost/db".to_owned(),
        "use process_identity::token_of_process2;".to_owned(),
        "UIProperty::IsPassword::from_raw2(x)".to_owned(),
        "token: state::HIDDEN_2x".to_owned(),
        "ref_token: \"axtok1:page-7:node-3\"".to_owned(),
        "token=crate::refs::new_snapshot_id2".to_owned(),
        "password: ${{ secrets.NPM_TOKEN }}".to_owned(),
        "PASSWORD=changeme123".to_owned(),
        "password=<your-password>".to_owned(),
        "\"js-tokens\": \"^4.0.0\"".to_owned(),
        "max_token: 4096".to_owned(),
        "let next_token = parse_token2(input)?;".to_owned(),
        "private_key: ./certs/server2.key.pub".to_owned(),
        "Authorization: Bearer $TOKEN".to_owned(),
        "Authorization: Bearer <token>".to_owned(),
        "postgres://user:password@localhost:5432/db".to_owned(),
        "https://${USER}:${PASS}@host.example".to_owned(),
        "git@github.com:org/repo.git and https://example.com:8080/a@b".to_owned(),
        "the sk-circle-fade-dot spinner, task-runner and risk-assessment".to_owned(),
        "npm_config_registry_url_for_the_whole_company_mirror2".to_owned(),
        join(&["if pem.starts_with(\"-----BEGIN ", "PRIVATE KEY-----\") {}"]),
    ] {
        assert_eq!(hits(&text), Vec::<&str>::new(), "{text}");
    }
}

#[test]
fn ranges_are_sorted_apart_and_on_character_boundaries() {
    let value = fake(20);
    let token = join(&["gh", "p_", &fake(36)]);
    let text = format!("é pass{}={value}žluť🙂 to{}={token} ü {token}", "word", "ken");
    let ranges = scan_secrets(&text);
    assert_eq!(ranges.len(), 3, "{ranges:?}");
    for range in &ranges {
        assert!(text.get(range.clone()).is_some(), "{range:?}");
    }
    assert!(ranges.windows(2).all(|pair| pair[0].end < pair[1].start), "{ranges:?}");
}

#[test]
fn addresses_the_user_typed() {
    for (typed, urls) in [
        ("read https://a.example/x.", vec!["https://a.example/x"]),
        ("(see https://a.example/wiki/A_(b)), ok?", vec!["https://a.example/wiki/A_(b)"]),
        ("[doc](HTTP://A.Example)!", vec!["http://a.example/"]),
        ("<https://a.example/?q=1&r=2>; https://a.example/?q=1&r=2", vec!["https://a.example/?q=1&r=2"]),
        (
            "adresa „https://a.example/č“ a http://127.0.0.1:8080/",
            vec!["https://a.example/%C4%8D", "http://127.0.0.1:8080/"],
        ),
        ("https://xn--pple-43d.com/", vec!["https://xn--pple-43d.com/"]),
    ] {
        assert_eq!(user_urls(typed), urls, "{typed}");
    }
}

#[test]
fn addresses_that_are_not_accepted() {
    for typed in [
        "ftp://a.example/x file:///etc/passwd ssh://a.example",
        "https://user@a.example/",
        "https://user:pw@a.example/",
        "https://good.example\\@evil.example/",
        "https://\u{430}pple.com/",
        "https://%D0%B0pple.com/",
        "https://a\u{200b}.example/",
        "https://a.example/\u{202e}gpj.exe",
        "https:///nohost http:// https://",
        "xhttps://a.example/ a.example www.a.example",
    ] {
        assert_eq!(user_urls(typed), Vec::<String>::new(), "{typed:?}");
    }
}

/// Inputs that make a careless scanner look at the same bytes again and again.
fn hostile(size: usize) -> Vec<(&'static str, String)> {
    let long = |name, unit: &str| (name, unit.repeat(size / unit.len() + 1));
    vec![
        long("begin without end", "-----BEGIN PRIVATE KEY-----"),
        long("names without space", &join(&["to", "ken="])),
        long("quoted names", &join(&["to", "ken=\""])),
        long("options", &join(&["--pwd", " "])),
        long("jwt pieces", "eyJaaaaaaaaaa."),
        long("bearer", "bearer "),
        long("schemes", "http://@:"),
        long("nested urls", "https://a/("),
        long("brackets", "https://a.example/)))))))))"),
        long("one word", "a"),
        long("multibyte", "é🙂="),
        ("newlines", "\n".repeat(size)),
    ]
}

#[test]
fn hostile_input_ends() {
    for (name, text) in hostile(100_000) {
        let start = std::time::Instant::now();
        let _ = (scan_secrets(&text), user_urls(&text));
        // Generous, for a debug build on a busy machine; a quadratic scan takes far longer.
        assert!(start.elapsed().as_secs() < 5, "{name}: {:?}", start.elapsed());
    }
}

#[test]
#[ignore = "timing, run with --release"]
#[allow(clippy::print_stdout, reason = "the numbers are the result")]
fn hostile_megabyte_timing() {
    for (name, text) in hostile(1 << 20) {
        let start = std::time::Instant::now();
        let found = scan_secrets(&text).len();
        let scan = start.elapsed();
        let urls = user_urls(&text).len();
        println!("{name}: scan {scan:?} ({found} hits), urls {:?} ({urls})", start.elapsed() - scan);
    }
}

/// `PAHREBA_SCAN_DIR=<folder> cargo test -p pahreba-guard false_alarms -- --ignored --nocapture`
#[test]
#[ignore = "needs a folder of real sources"]
#[allow(clippy::print_stdout, reason = "the numbers are the result")]
fn false_alarms_in_a_folder() {
    let Some(root) = std::env::var_os("PAHREBA_SCAN_DIR") else { return };
    let mut folders = vec![std::path::PathBuf::from(root)];
    let (mut bytes, mut files, mut found) = (0, 0, 0);
    let mut time = std::time::Duration::ZERO;
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            let kind = entry.file_type().unwrap();
            // Files that may hold real secrets are not even opened.
            if crate::classify(&path.to_string_lossy()) == pahreba_contracts::PathClass::Secret {
                continue;
            }
            if kind.is_dir() {
                folders.push(path);
            } else if kind.is_file()
                && let Ok(text) = std::fs::read_to_string(&path)
            {
                bytes += text.len();
                files += 1;
                let start = std::time::Instant::now();
                let ranges = scan_secrets(&text);
                time += start.elapsed();
                found += ranges.len();
                for range in ranges {
                    let shown: String = text[range.clone()].chars().take(24).collect();
                    println!("{}:{}: {shown:?}", path.display(), range.start);
                }
            }
        }
    }
    let megabytes = bytes as f64 / f64::from(1 << 20);
    println!("{files} text files, {megabytes:.1} MB, {found} hits, {:.2} per MB, {time:?}", found as f64 / megabytes);
}
