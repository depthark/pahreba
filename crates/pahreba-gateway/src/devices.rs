//! Who may connect: paired devices and open pairing codes, in one private file.
//!
//! Only SHA-256 digests of tokens and codes are kept. Every change happens under a file lock and
//! replaces the file in one step, so that the gateway and a `pahreba` command can both work on it. A
//! file that cannot be read or understood means that no device is let in.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use pahreba_contracts::gateway::Right;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::{Context, Error};

/// How long a pairing code can be used.
pub const CODE_LIFE: Duration = Duration::from_secs(10 * 60);
const FILE: &str = "devices.json";
const LOCK: &str = "devices.lock";
const MAX_DEVICES: usize = 64;
const MAX_CODES: usize = 8;
/// A browser keeps its token only as long as its tab, and nobody removes it by hand.
const MAX_TABS: usize = 8;
const NAME_CHARS: usize = 60;

/// A paired device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub right: Right,
    pub added_ms: u64,
    pub used_ms: Option<u64>,
    /// A tab on this computer. The least used ones give way to a new one.
    #[serde(default)]
    tab: bool,
    token: String,
}

#[derive(Serialize, Deserialize)]
struct Code {
    digest: String,
    name: String,
    right: Right,
    expires_ms: u64,
    #[serde(default)]
    tab: bool,
}

#[derive(Default, Serialize, Deserialize)]
struct Book {
    devices: Vec<Device>,
    codes: Vec<Code>,
}

impl Book {
    fn make_room_for_tab(&mut self) {
        let mut tabs: Vec<_> = self.devices.iter().filter(|device| device.tab).collect();
        tabs.sort_by_key(|device| std::cmp::Reverse(device.used_ms.unwrap_or(device.added_ms)));
        let old: Vec<String> = tabs.into_iter().skip(MAX_TABS - 1).map(|device| device.id.clone()).collect();
        self.devices.retain(|device| !old.contains(&device.id));
    }
}

/// What a redeemed code gives. The token is not stored and cannot be shown again.
pub struct Paired {
    pub id: String,
    pub right: Right,
    pub token: String,
}

/// The device list in a folder.
#[derive(Clone, Debug)]
pub struct Devices {
    folder: PathBuf,
}

pub(crate) fn now_ms() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `count` random bytes of the system, as hex.
pub(crate) fn secret(count: usize) -> Result<String, Error> {
    let mut bytes = vec![0; count];
    getrandom::fill(&mut bytes).map_err(|_| Error::Devices("the system gives no random numbers"))?;
    Ok(hex(&bytes))
}

pub(crate) fn digest(secret: &str) -> String {
    hex(&Sha256::digest(secret.as_bytes()))
}

/// In constant time, so that the time taken tells nothing about the stored value.
pub(crate) fn same(a: &str, b: &str) -> bool {
    a.as_bytes().ct_eq(b.as_bytes()).into()
}

/// One line without control characters, at most `max` characters.
pub(crate) fn clean(text: &str, max: usize) -> String {
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    let line: String = text.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| !hidden(*c)).collect();
    line.trim().chars().take(max).collect::<String>().trim_end().to_owned()
}

/// Makes the folder if needed and closes it to others. Changing the mode fails for a folder that is
/// not ours.
pub(crate) fn private_folder(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)?;
    if !fs::symlink_metadata(path)?.is_dir() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    #[cfg(unix)]
    fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    Ok(())
}

fn private_file() -> OpenOptions {
    #[cfg_attr(windows, allow(unused_mut, reason = "only Unix sets a mode"))]
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

/// Replaces a file in one step, readable only by us.
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let new = path.with_extension(format!("new-{}", std::process::id()));
    // Never written through something that is there already, such as a link.
    drop(fs::remove_file(&new));
    let mut file = private_file().write(true).create_new(true).open(&new)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(&new, path)
}

impl Devices {
    /// Uses `folder`, which is made if missing and closed to others.
    pub fn open(folder: &Path) -> Result<Self, Error> {
        private_folder(folder).context("make the folder of the gateway")?;
        Ok(Self { folder: folder.to_owned() })
    }

    fn lock(&self) -> Result<File, Error> {
        let path = self.folder.join(LOCK);
        let file = private_file().read(true).write(true).create(true).truncate(false).open(path);
        let file = file.context("lock the device list")?;
        file.lock().context("lock the device list")?;
        Ok(file)
    }

    fn load(&self) -> Result<Book, Error> {
        let path = self.folder.join(FILE);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Book::default()),
            Err(error) => return Err(error).context("read the device list"),
        };
        #[cfg(unix)]
        {
            let mode = fs::metadata(&path).context("read the device list")?.permissions();
            if std::os::unix::fs::PermissionsExt::mode(&mode) & 0o077 != 0 {
                return Err(Error::Devices("devices.json is open to others; make it 0600 or delete it"));
            }
        }
        serde_json::from_slice(&bytes).map_err(|_| Error::Devices("devices.json is damaged; delete it and pair again"))
    }

    fn change<T>(&self, change: impl FnOnce(&mut Book) -> Result<T, Error>) -> Result<T, Error> {
        let _lock = self.lock()?;
        let mut book = self.load()?;
        let now = now_ms();
        book.codes.retain(|code| code.expires_ms > now);
        let done = change(&mut book)?;
        let bytes = serde_json::to_vec_pretty(&book).map_err(io::Error::from).context("write the device list")?;
        write_private(&self.folder.join(FILE), &bytes).context("write the device list")?;
        Ok(done)
    }

    /// A new one-time code for a device with this name and right. It works once, for ten minutes.
    pub fn pair(&self, name: &str, right: Right) -> Result<String, Error> {
        self.code(name, right, false)
    }

    /// The same for a browser on this computer. Only the few newest ones are kept.
    pub fn pair_tab(&self, name: &str, right: Right) -> Result<String, Error> {
        self.code(name, right, true)
    }

    fn code(&self, name: &str, right: Right, tab: bool) -> Result<String, Error> {
        let code = secret(16)?;
        let mut name = clean(name, NAME_CHARS);
        if name.is_empty() {
            "device".clone_into(&mut name);
        }
        let expires_ms = now_ms() + CODE_LIFE.as_millis() as u64;
        let entry = Code { digest: digest(&code), name, right, expires_ms, tab };
        self.change(|book| {
            // The oldest open code gives way.
            if book.codes.len() >= MAX_CODES {
                book.codes.remove(0);
            }
            book.codes.push(entry);
            Ok(code)
        })
    }

    /// Turns a code into a device with its own token. The code is used up.
    pub fn redeem(&self, code: &str) -> Result<Paired, Error> {
        let token = secret(32)?;
        let id = secret(6)?;
        let wanted = digest(code);
        self.change(|book| {
            let at = book.codes.iter().position(|c| same(&c.digest, &wanted));
            let at = at.ok_or(Error::Devices("this code does not work; make a new one"))?;
            if book.codes.get(at).is_some_and(|code| code.tab) {
                book.make_room_for_tab();
            }
            if book.devices.len() >= MAX_DEVICES {
                return Err(Error::Devices("too many devices; remove one first"));
            }
            let code = book.codes.remove(at);
            book.devices.push(Device {
                id: id.clone(),
                name: code.name,
                right: code.right,
                added_ms: now_ms(),
                used_ms: None,
                tab: code.tab,
                token: digest(&token),
            });
            Ok(Paired { id, right: code.right, token })
        })
    }

    pub fn list(&self) -> Result<Vec<Device>, Error> {
        Ok(self.load()?.devices)
    }

    /// Removes a device. A running gateway closes its connections. `false` when there is none.
    pub fn remove(&self, id: &str) -> Result<bool, Error> {
        self.change(|book| {
            let before = book.devices.len();
            book.devices.retain(|device| device.id != id);
            Ok(book.devices.len() != before)
        })
    }

    /// The device whose token has this digest, with its last use noted.
    pub(crate) fn enter(&self, token_digest: &str) -> Option<Device> {
        self.change(|book| {
            let device = book.devices.iter_mut().find(|d| same(&d.token, token_digest));
            let device = device.ok_or(Error::Devices("not paired"))?;
            device.used_ms = Some(now_ms());
            Ok(device.clone())
        })
        .ok()
    }

    /// Changes whenever the file is replaced. Cheap, to notice what other processes did.
    pub(crate) fn stamp(&self) -> Option<(u64, u64, Option<SystemTime>)> {
        let meta = fs::metadata(self.folder.join(FILE)).ok()?;
        #[cfg(unix)]
        let inode = std::os::unix::fs::MetadataExt::ino(&meta);
        #[cfg(windows)]
        let inode = 0;
        Some((inode, meta.len(), meta.modified().ok()))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed step must fail the test")]
mod tests {
    use super::*;

    fn book() -> (tempfile::TempDir, Devices) {
        let temp = tempfile::tempdir().unwrap();
        let devices = Devices::open(&temp.path().join("gateway")).unwrap();
        (temp, devices)
    }

    #[test]
    fn a_code_works_once_and_nothing_secret_is_stored() {
        let (_temp, devices) = book();
        let code = devices.pair("my\u{1b} phone\n", Right::Work).unwrap();
        assert_eq!(code.len(), 32, "128 bits");
        let paired = devices.redeem(&code).unwrap();
        assert!(devices.redeem(&code).is_err(), "a second time");
        let text = fs::read_to_string(devices.folder.join(FILE)).unwrap();
        assert!(!text.contains(&code) && !text.contains(&paired.token), "{text}");
        assert_eq!(devices.list().unwrap()[0].name, "my phone");
        assert_eq!(devices.enter(&digest(&paired.token)).unwrap().id, paired.id);
        assert!(devices.list().unwrap()[0].used_ms.is_some());
        assert!(devices.remove(&paired.id).unwrap());
        assert!(devices.enter(&digest(&paired.token)).is_none());
    }

    #[test]
    fn tabs_of_this_computer_give_way_and_other_devices_stay() {
        let (_temp, devices) = book();
        devices.redeem(&devices.pair("phone", Right::Work).unwrap()).unwrap();
        let mut last = Vec::new();
        for _ in 0..70 {
            last.push(devices.redeem(&devices.pair_tab("browser", Right::Approve).unwrap()).unwrap());
        }
        let all = devices.list().unwrap();
        assert_eq!(all.len(), 1 + MAX_TABS);
        assert_eq!(all[0].name, "phone");
        assert!(devices.enter(&digest(&last[69].token)).is_some());
        assert!(devices.enter(&digest(&last[0].token)).is_none());
    }

    #[test]
    fn a_code_that_is_too_old_does_not_work() {
        let (_temp, devices) = book();
        let code = devices.pair("phone", Right::Work).unwrap();
        let path = devices.folder.join(FILE);
        let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let expires = json["codes"][0]["expires_ms"].as_u64().unwrap();
        assert!((now_ms() + 590_000..=now_ms() + 600_000).contains(&expires), "ten minutes");
        json["codes"][0]["expires_ms"] = (now_ms() - 1).into();
        write_private(&path, &serde_json::to_vec(&json).unwrap()).unwrap();
        assert!(devices.redeem(&code).is_err());
        assert!(devices.list().unwrap().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_damaged_or_open_list_lets_nobody_in_and_is_not_overwritten() {
        use std::os::unix::fs::PermissionsExt;
        let (_temp, devices) = book();
        let code = devices.pair("phone", Right::Approve).unwrap();
        let token = devices.redeem(&code).unwrap().token;
        let path = devices.folder.join(FILE);
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(devices.enter(&digest(&token)).is_none());
        write_private(&path, b"{broken").unwrap();
        assert!(devices.enter(&digest(&token)).is_none());
        assert!(devices.pair("other", Right::Read).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"{broken");
    }
}
