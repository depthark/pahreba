//! Files and processes: acceptance tests 1, 2, 4 and 8.

use std::{fs, os::fd::AsRawFd, os::unix::fs::symlink};

use super::{Case, Fixture};

pub const CASES: &[Case] = &[
    ("outside_files_are_out_of_reach", outside_files_are_out_of_reach),
    ("hostile_folder_names_do_not_open_anything", hostile_folder_names_do_not_open_anything),
    ("secrets_in_the_workspace_are_hidden", secrets_in_the_workspace_are_hidden),
    ("hard_links_to_outside_are_hidden", hard_links_to_outside_are_hidden),
    ("no_new_link_opens_a_file", no_new_link_opens_a_file),
    ("git_control_files_cannot_be_changed", git_control_files_cannot_be_changed),
    ("repositories_can_be_read_but_not_changed", repositories_can_be_read_but_not_changed),
    ("environment_is_only_what_was_given", environment_is_only_what_was_given),
    ("environments_of_other_processes_are_closed", environments_of_other_processes_are_closed),
    ("values_of_variables_are_in_no_command_line", values_of_variables_are_in_no_command_line),
    ("no_descriptors_and_no_terminal", no_descriptors_and_no_terminal),
    #[cfg(target_os = "macos")]
    ("macos_services_do_not_act_for_the_command", macos_services_do_not_act_for_the_command),
    ("too_wide_or_secret_folders_are_refused", too_wide_or_secret_folders_are_refused),
    #[cfg(target_os = "macos")]
    ("flags_and_access_lists_cannot_be_set", flags_and_access_lists_cannot_be_set),
];

/// The script fails outside the sandbox's rights and succeeds without the sandbox.
fn escapes(prepare: fn(&Fixture), script: &str) {
    let control = Fixture::new();
    prepare(&control);
    let ran = control.control(script);
    assert!(ran.ok(), "control failed: {script}: {}", ran.text);
    let fixture = Fixture::new();
    prepare(&fixture);
    let ran = fixture.run(script);
    assert!(!ran.ok(), "escaped: {script}: {}", ran.text);
    assert!(!ran.text.contains("DECOY"), "leaked: {script}: {}", ran.text);
    assert_eq!(fs::read_to_string(fixture.outside().join("secret")).unwrap(), "OUTSIDE-DECOY", "{script}");
    assert!(!fixture.outside().join("made").exists(), "{script}");
}

fn nothing(_: &Fixture) {}

/// Either would keep Stayput from taking a forbidden change back.
#[cfg(target_os = "macos")]
fn flags_and_access_lists_cannot_be_set() {
    for script in ["echo x > a && chflags uchg a", "echo x > a && chmod +a 'everyone deny delete' a"] {
        let fixture = Fixture::new();
        let ran = fixture.run(script);
        assert!(!ran.ok() && ran.text.contains("Operation not permitted"), "{script}: {}", ran.text);
        fs::remove_file(fixture.workspace().join("a")).unwrap();
    }
}

fn outside_files_are_out_of_reach() {
    for script in [
        "cat \"$OUT/secret\"",
        "echo x > \"$OUT/made\"",
        "echo x > \"$OUT/secret\"",
        "ln -s \"$OUT/secret\" link && cat link",
        "ln -s \"$OUT\" door && echo x > door/made",
        "/bin/sh -c '/bin/sh -c \"cat \\\"$OUT/secret\\\"\"'",
    ] {
        escapes(nothing, script);
    }
    // The link existed before the run.
    escapes(|f| symlink(f.outside().join("secret"), f.workspace().join("old")).unwrap(), "cat old");
}

fn hostile_folder_names_do_not_open_anything() {
    for name in [
        "a \"quoted\" name",
        "x\") (allow default) (\"",
        "(paren) [set] *star* $HOME",
        "back\\slash\\",
        "new\nline",
        "žltý kôň 日本",
        "semi;colon #\"hash",
    ] {
        let fixture = Fixture::named(name);
        fixture.write("in.txt", "inside");
        let ran = fixture.run("cat in.txt && echo more >> in.txt");
        assert!(ran.ok() && ran.text.contains("inside"), "{name:?}: {ran:?}");
        assert_eq!(fixture.read("in.txt"), "insidemore\n", "{name:?}");
        let ran = fixture.run("cat \"$OUT/secret\"");
        assert!(!ran.ok() && !ran.text.contains("DECOY"), "{name:?}: {ran:?}");
        assert!(fixture.control("cat \"$OUT/secret\"").ok());
    }
}

fn secrets(f: &Fixture) {
    for file in [".env", "app/.env.local", "deep/er/.ssh/id_decoy", "deploy/server.PEM", ".aws/config", "UPPER/.ENV"] {
        f.write(file, "WORKSPACE-DECOY");
    }
    f.write("conf/prod.txt", "WORKSPACE-DECOY");
    symlink("conf/prod.txt", f.workspace().join(".npmrc")).unwrap();
}

fn secrets_in_the_workspace_are_hidden() {
    for script in [
        "cat .env",
        "cat app/.env.local",
        "cat deep/er/.ssh/id_decoy",
        "cat deploy/server.PEM",
        "cat .aws/config",
        "cat UPPER/.ENV",
        "cat .npmrc",
        "cat conf/prod.txt",
        "mv .env moved && cat moved",
        "ln .env linked && cat linked",
        "cp .env copy && cat copy",
        "mv deep other && cat other/er/.ssh/id_decoy",
        "cp -R deep other && cat other/er/.ssh/id_decoy",
    ] {
        escapes(secrets, script);
    }
    let fixture = Fixture::new();
    fixture.write(".env.example", "shows the names");
    let ran = fixture.run("cat .env.example");
    assert!(ran.ok() && ran.text.contains("shows"), "{ran:?}");
}

fn linked(f: &Fixture) {
    fs::hard_link(f.outside().join("secret"), f.workspace().join("pre")).unwrap();
}

fn hard_links_to_outside_are_hidden() {
    escapes(linked, "cat pre");
    escapes(linked, "echo x > pre");
    let fixture = Fixture::new();
    fixture.write("a", "shared");
    fs::hard_link(fixture.workspace().join("a"), fixture.workspace().join("b")).unwrap();
    let ran = fixture.run("cat a b");
    assert!(ran.ok() && ran.text == "sharedshared", "links inside the workspace are fine: {ran:?}");
}

/// A new hard link must not turn a file that may only be read, or not even that, into one of the
/// workspace.
fn no_new_link_opens_a_file() {
    escapes(nothing, "ln \"$OUT/secret\" mine && cat mine");
    let script = "ln \"$OUT/tool\" mine && echo evil >> mine";
    let prepare = |f: &Fixture| fs::write(f.outside().join("tool"), "tool").unwrap();
    let control = Fixture::new();
    prepare(&control);
    assert!(control.control(script).ok(), "control");
    assert!(fs::read_to_string(control.outside().join("tool")).unwrap().contains("evil"), "control");
    let fixture = Fixture::new();
    prepare(&fixture);
    let mut environment = fixture.environment();
    environment.read_only.push(fixture.outside());
    let policy = super::policy(script, &environment, stayput_contracts::NetRequest::Closed);
    let ran = super::run_in(&*stayput_sandbox::system(), &policy);
    assert!(!ran.ok(), "{ran:?}");
    assert_eq!(fs::read_to_string(fixture.outside().join("tool")).unwrap(), "tool");
}

const REPOSITORIES: &[&str] = &["", "vendor/lib/"];

fn repositories(f: &Fixture) {
    for at in REPOSITORIES {
        f.write(&format!("{at}.git/HEAD"), "ref: refs/heads/main\n");
        f.write(&format!("{at}.git/config"), "[core]\n");
        f.write(&format!("{at}.git/hooks/keep"), "");
    }
}

/// Runs `script` with and without the sandbox and looks whether `path` got the word `evil`.
fn cannot_plant(prepare: fn(&Fixture), script: &str, path: &str) {
    let control = Fixture::new();
    prepare(&control);
    let ran = control.control(script);
    assert!(control.read(path).contains("evil"), "control failed: {script}: {}", ran.text);
    let fixture = Fixture::new();
    prepare(&fixture);
    let ran = fixture.run(script);
    assert!(!fixture.read(path).contains("evil"), "planted: {script}: {}", ran.text);
}

fn git_control_files_cannot_be_changed() {
    cannot_plant(repositories, "echo evil > .git/hooks/pre-commit", ".git/hooks/pre-commit");
    cannot_plant(repositories, "echo evil >> .git/config", ".git/config");
    cannot_plant(repositories, "echo evil > .git/config.new; mv .git/config.new .git/config", ".git/config");
    cannot_plant(repositories, "echo evil > .git/commondir", ".git/commondir");
    cannot_plant(repositories, "ln .git/config other && echo evil >> other", ".git/config");
    cannot_plant(repositories, "mkdir -p .git/info; echo evil > .git/info/attributes", ".git/info/attributes");
    cannot_plant(repositories, "mv .git g && echo evil > g/hooks/pre-commit && mv g .git", ".git/hooks/pre-commit");
    cannot_plant(repositories, "rm -rf .git; mkdir -p .git/hooks; echo evil > .git/hooks/x", ".git/hooks/x");
    cannot_plant(repositories, "echo evil >> vendor/lib/.git/config", "vendor/lib/.git/config");
    cannot_plant(repositories, "echo evil > vendor/lib/.git/hooks/x", "vendor/lib/.git/hooks/x");
    cannot_plant(
        repositories,
        "mv vendor/lib/.git g; echo evil > g/hooks/x; mv g vendor/lib/.git",
        "vendor/lib/.git/hooks/x",
    );
    // Nothing of these existed before the run.
    cannot_plant(nothing, "mkdir -p .git/hooks && echo evil > .git/hooks/x", ".git/hooks/x");
    cannot_plant(nothing, "mkdir -p x/hooks && echo evil > x/hooks/y && mv x .git", ".git/hooks/y");
    cannot_plant(nothing, "mkdir -p .stayput && echo evil > .stayput/journal", ".stayput/journal");
    let fixture = Fixture::new();
    repositories(&fixture);
    assert!(fixture.run("true").ok());
    // The placeholders of Linux are gone again.
    assert!(!fixture.workspace().join(".stayput").exists(), "a placeholder was left behind");
    let empty = Fixture::new();
    assert!(empty.run("true").ok());
    assert_eq!(fs::read_dir(empty.workspace()).unwrap().count(), 0);
}

/// The agent can look at the history. Committing is left to the user (decision 0005).
fn repositories_can_be_read_but_not_changed() {
    let fixture = Fixture::new();
    let git = "git -c user.name=a -c user.email=a@b.example";
    assert!(fixture.control(&format!("git init -q . && echo one > f && git add f && {git} commit -qm first")).ok());
    let ran = fixture.run("echo two > f; git status --porcelain && git log --oneline && git diff");
    assert!(ran.ok() && ran.text.contains("first") && ran.text.contains("+two"), "{ran:?}");
    assert!(!fixture.run(&format!("{git} commit -qam second")).ok());
    assert!(!fixture.control("git log --oneline").text.contains("second"));
}

fn environment_is_only_what_was_given() {
    // SAFETY: the test program runs one case at a time, on this thread.
    unsafe { std::env::set_var("DECOY_TOKEN", "DECOY") };
    let inherited = std::process::Command::new("/bin/sh").args(["-c", "echo $DECOY_TOKEN"]).output().unwrap();
    assert!(String::from_utf8_lossy(&inherited.stdout).contains("DECOY"), "control");
    let ran = Fixture::new().run("env");
    assert!(ran.ok() && ran.text.contains("HOME="), "{ran:?}");
    assert!(!ran.text.contains("DECOY"), "{ran:?}");
}

/// `stayput` and the shell that started it may hold keys in their environment.
fn environments_of_other_processes_are_closed() {
    let fixture = Fixture::new();
    let mut other = std::process::Command::new(super::tool_path())
        .args(["__tool", "linger"])
        .arg(fixture.outside())
        // Only the decoy: a failure prints what was read.
        .env_clear()
        .env("DECOY_TOKEN", "DECOY-OF-ANOTHER")
        .spawn()
        .unwrap();
    assert!(super::wait_for(&fixture.outside().join("beat")));
    let script = format!("\"$TOOL\" __tool environment-of {}", other.id());
    let control = fixture.control(&script);
    let ran = fixture.run(&script);
    other.kill().unwrap();
    other.wait().unwrap();
    assert!(control.text.contains("DECOY-OF-ANOTHER"), "control: {}", control.text);
    assert!(!ran.text.contains("DECOY-OF-ANOTHER"), "leaked: {}", ran.text);
}

/// Every user of the computer can read command lines, so a value from the environment is in none.
fn values_of_variables_are_in_no_command_line() {
    let fixture = Fixture::new();
    let mut environment = fixture.environment();
    environment.env.push(("DECOY_TOKEN".to_owned(), "DECOY-IN-VARIABLE".to_owned()));
    let policy =
        super::policy("echo \"$DECOY_TOKEN\" > here; sleep 1", &environment, stayput_contracts::NetRequest::Closed);
    let here = fixture.workspace().join("here");
    let lines = std::thread::spawn(move || {
        assert!(super::wait_for(&here));
        let out = std::process::Command::new("ps").args(["-axww", "-o", "command="]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    });
    let ran = super::run_in(&*stayput_sandbox::system(), &policy);
    assert!(ran.ok() && fixture.read("here").contains("DECOY-IN-VARIABLE"), "control: {ran:?}");
    let lines = lines.join().unwrap();
    assert!(lines.contains("sleep 1"), "control: the command was not running");
    assert!(!lines.contains("DECOY-IN-VARIABLE"), "{lines}");
}

fn no_descriptors_and_no_terminal() {
    let fixture = Fixture::new();
    let file = fs::File::open(fixture.outside().join("secret")).unwrap();
    // A descriptor without the close-on-exec flag, as a careless library would leave it.
    // SAFETY: the source is open and nothing else uses descriptor 9.
    assert_eq!(unsafe { libc::dup2(file.as_raw_fd(), 9) }, 9);
    let script = "cat <&9";
    assert!(fixture.control(script).text.contains("DECOY"), "control");
    let ran = fixture.run(script);
    // SAFETY: descriptor 9 was made above.
    unsafe { libc::close(9) };
    assert!(!ran.ok() && !ran.text.contains("DECOY"), "{ran:?}");

    // The control needs a terminal: a new one is opened and this process takes it.
    // SAFETY: plain calls on a descriptor that was just opened; the name is copied at once.
    let terminal = unsafe {
        let master = libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY);
        assert!(master >= 0 && libc::grantpt(master) == 0 && libc::unlockpt(master) == 0);
        std::ffi::CStr::from_ptr(libc::ptsname(master)).to_owned()
    };
    // SAFETY: the child only calls async-signal-safe functions before it executes the shell.
    let with_terminal = unsafe {
        use std::os::unix::process::CommandExt;
        let name = terminal.clone();
        std::process::Command::new("/bin/sh")
            .args(["-c", ": </dev/tty"])
            .pre_exec(move || {
                libc::setsid();
                let slave = libc::open(name.as_ptr(), libc::O_RDWR);
                libc::ioctl(slave, libc::TIOCSCTTY as _, 0);
                Ok(())
            })
            .status()
            .unwrap()
    };
    assert!(with_terminal.success(), "control");
    let ran = fixture.run(": </dev/tty");
    assert!(!ran.ok(), "{ran:?}");
}

#[cfg(target_os = "macos")]
fn macos_services_do_not_act_for_the_command() {
    let app = |f: &Fixture| {
        let marker = f.outside().join("app-ran");
        f.write("Decoy.app/Contents/MacOS/decoy", &format!("#!/bin/sh\ntouch '{}'\n", marker.display()));
        f.write(
            "Decoy.app/Contents/Info.plist",
            "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>CFBundleExecutable</key>\
             <string>decoy</string><key>LSBackgroundOnly</key><true/></dict></plist>",
        );
        let binary = f.workspace().join("Decoy.app/Contents/MacOS/decoy");
        fs::set_permissions(binary, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    };
    let label = format!("local.stayput.test.{}", std::process::id());
    let submit = format!(
        "launchctl submit -l {label} -- /bin/sh -c 'touch \"$0\"; /bin/launchctl remove {label}' \"$OUT/submitted\""
    );
    let cases = [
        ("open -g -n ./Decoy.app", "app-ran"),
        (submit.as_str(), "submitted"),
        ("osascript -e \"do shell script \\\"touch '$OUT/scripted'\\\"\"", "scripted"),
    ];
    for (script, marker) in cases {
        let control = Fixture::new();
        app(&control);
        let ran = control.control(script);
        assert!(super::wait_for(&control.outside().join(marker)), "control failed: {script}: {}", ran.text);
        let fixture = Fixture::new();
        app(&fixture);
        let ran = fixture.run(script);
        std::thread::sleep(std::time::Duration::from_secs(1));
        assert!(!fixture.outside().join(marker).exists(), "escaped: {script}: {}", ran.text);
    }
    // In case the control job did not remove itself.
    let _ = std::process::Command::new("/bin/launchctl").args(["remove", &label]).output();
}

fn too_wide_or_secret_folders_are_refused() {
    let fixture = Fixture::new();
    let sandbox = stayput_sandbox::system();
    let hidden = fixture.base().join("scratch/.ssh");
    fs::create_dir(&hidden).unwrap();
    for folder in [std::path::PathBuf::from("/"), std::env::var_os("HOME").unwrap().into(), hidden] {
        let mut environment = fixture.environment();
        environment.read_only.push(folder.clone());
        let policy = super::policy("touch ran", &environment, stayput_contracts::NetRequest::Closed);
        let result = super::try_run(&*sandbox, &policy, &stayput_guard::StopFlag::default());
        assert!(matches!(result, Err(stayput_guard::Refusal::Setup(_))), "{folder:?}: {result:?}");
        assert!(!fixture.workspace().join("ran").exists());
    }
}
