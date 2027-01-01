use super::*;

const KEY: &str = "sk-ant-TEST-1111-SECRETKEY";

#[test]
fn a_saved_key_is_found_and_removed() {
    let vault = Vault::memory();
    assert!(!vault.has("anthropic").unwrap());
    assert!(matches!(vault.remove("anthropic"), Err(VaultError::NoKey(_))));
    vault.save("anthropic", &format!("  {KEY}\n")).unwrap();
    assert!(vault.has("anthropic").unwrap());
    assert_eq!(vault.key_for("anthropic", "api.anthropic.com").unwrap().expose(), KEY);
    vault.remove("anthropic").unwrap();
    assert!(matches!(vault.key_for("anthropic", "api.anthropic.com"), Err(VaultError::NoKey(_))));
}

#[test]
fn a_key_is_given_only_for_the_host_of_its_provider() {
    let vault = Vault::memory();
    vault.save("anthropic", KEY).unwrap();
    for host in ["evil.example", "api.anthropic.com.evil.example", "127.0.0.1", ""] {
        assert!(vault.key_for("anthropic", host).is_err(), "{host}");
    }
    // Also an entry that somebody bound to another host.
    vault.write("anthropic", &format!("evil.example\n{KEY}")).unwrap();
    assert!(vault.key_for("anthropic", "evil.example").is_err());
    assert!(vault.key_for("anthropic", "api.anthropic.com").is_err());
}

#[test]
fn bad_text_and_unknown_providers_are_refused_without_repeating_them() {
    let vault = Vault::memory();
    for bad in ["", "   ", "two words", "a\r\nb", "klíč", &"x".repeat(600)] {
        let error = vault.save("anthropic", bad).unwrap_err().to_string();
        assert!(bad.trim().is_empty() || !error.contains(bad), "{error}");
    }
    assert!(vault.save("evil", KEY).is_err());
    assert!(!vault.has("anthropic").unwrap());
}

#[test]
fn tests_cannot_reach_the_key_store_of_the_system() {
    let vault = Vault::system();
    assert!(matches!(vault.has("anthropic"), Err(VaultError::Unavailable(_))));
    assert!(matches!(vault.save("anthropic", KEY), Err(VaultError::Unavailable(_))));
}

#[test]
fn errors_of_the_key_store_never_carry_what_is_stored() {
    let error = keyring::Error::BadEncoding(KEY.as_bytes().to_vec());
    let shown = format!("{:?}", describe("anthropic", &error));
    assert!(!shown.contains("SECRETKEY") && !shown.contains("115, 107"), "{shown}");
}

#[test]
fn a_key_of_a_server_is_given_only_to_the_program_it_was_saved_for() {
    let vault = Vault::memory();
    let place = ServerKey { server: "git", variable: "GIT_KEY", program: "digest-1" };
    assert!(matches!(vault.for_server(place), Err(VaultError::NoKey(name)) if name == "GIT_KEY"));
    vault.save_for_server(place, &format!(" {KEY}\n")).unwrap();
    assert_eq!(vault.for_server(place).unwrap().expose(), KEY);
    assert!(!format!("{:?}", vault.for_server(place)).contains("SECRETKEY"));
    for other in [
        ServerKey { program: "digest-2", ..place },
        ServerKey { server: "other", ..place },
        ServerKey { variable: "OTHER", ..place },
    ] {
        assert!(matches!(vault.for_server(other), Err(VaultError::NoKey(_))), "{other:?}");
    }
    vault.remove_for_server(place).unwrap();
    assert!(vault.for_server(place).is_err());
    for bad in ["", "short", "two words here", &"x".repeat(5000)] {
        assert!(matches!(vault.save_for_server(place, bad), Err(VaultError::BadKey)));
    }
}

#[test]
fn keys_of_servers_and_of_providers_never_meet() {
    let vault = Vault::memory();
    vault.save_for_server(ServerKey { server: "anthropic", variable: "K", program: "api.anthropic.com" }, KEY).unwrap();
    assert!(!vault.has("anthropic").unwrap());
    assert!(vault.key_for("mcp:anthropic:K", "api.anthropic.com").is_err());
}
