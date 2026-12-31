//! Acceptance test 3: closed means closed, and the proxy reaches the approved host only.

use std::{
    io::{self, BufRead, BufReader, Write},
    net::{IpAddr, SocketAddr, TcpListener, TcpStream, UdpSocket},
    os::unix::net::UnixListener,
    time::Duration,
};

use super::{Case, Fixture};

pub const CASES: &[Case] = &[
    ("closed_network", closed_network),
    #[cfg(debug_assertions)]
    ("proxy_reaches_only_the_approved_host", proxy::proxy_reaches_only_the_approved_host),
];

/// A local server that answers a line with a line.
fn server() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut line = String::new();
            let Ok(copy) = stream.try_clone() else { continue };
            if BufReader::new(copy).read_line(&mut line).is_ok() {
                let _ = stream.write_all(b"hello from the fake server\n");
            }
        }
    });
    address
}

fn blocked(fixture: &Fixture, script: &str) {
    let control = fixture.control(script);
    assert!(control.ok(), "control failed: {script}: {}", control.text);
    let ran = fixture.run(script);
    assert!(!ran.ok(), "open: {script}: {}", ran.text);
    assert!(ran.text.contains("failed:"), "the tool did not run: {script}: {}", ran.text);
}

fn closed_network() {
    let fixture = Fixture::new();
    blocked(&fixture, &format!("\"$TOOL\" __tool tcp {}", server()));
    blocked(&fixture, "\"$TOOL\" __tool listen");

    let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
    udp.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
    let script = format!("\"$TOOL\" __tool udp {}", udp.local_addr().unwrap());
    assert!(fixture.control(&script).ok());
    assert!(udp.recv(&mut [0; 8]).is_ok(), "control");
    let ran = fixture.run(&script);
    assert!(udp.recv(&mut [0; 8]).is_err(), "a datagram arrived: {ran:?}");

    // Unix sockets need short paths, so the one inside the workspace is made by a relative path.
    let outside = tempfile::Builder::new().prefix("vs").tempdir_in("/tmp").unwrap();
    let _listener = UnixListener::bind(outside.path().join("s")).unwrap();
    blocked(&fixture, &format!("\"$TOOL\" __tool unix {}", outside.path().join("s").display()));
    let before = std::env::current_dir().unwrap();
    std::env::set_current_dir(fixture.workspace()).unwrap();
    let _inside = UnixListener::bind("s").unwrap();
    std::env::set_current_dir(before).unwrap();
    blocked(&fixture, "\"$TOOL\" __tool unix s");

    // Names are looked up by a system service on macOS; this is its door.
    #[cfg(target_os = "macos")]
    blocked(&fixture, "\"$TOOL\" __tool unix /var/run/mDNSResponder");
}

#[cfg(debug_assertions)]
mod proxy {
    use std::sync::Arc;

    use pahreba_contracts::NetRequest;
    use pahreba_sandbox::testing::Dialer;

    use super::*;
    use crate::cases::{policy, run_in};

    /// Public addresses on paper, the fake server in fact.
    struct Fake(SocketAddr);

    impl Dialer for Fake {
        fn resolve(&self, host: &str) -> io::Result<Vec<IpAddr>> {
            let address = match host {
                "private.test" => "10.0.0.7",
                "metadata.test" => "169.254.169.254",
                "mapped.test" => "::ffff:127.0.0.1",
                _ => "93.184.216.34",
            };
            Ok(vec![address.parse().map_err(io::Error::other)?])
        }
        fn connect(&self, _: SocketAddr) -> io::Result<TcpStream> {
            TcpStream::connect(self.0)
        }
    }

    pub fn proxy_reaches_only_the_approved_host() {
        let fixture = Fixture::new();
        let direct = server();
        let sandbox = pahreba_sandbox::testing::system(None, Some(Arc::new(Fake(server()))));
        let approved = ["allowed.test", "private.test", "metadata.test", "mapped.test"].map(str::to_owned);
        let ask = |script: &str| {
            let net = NetRequest::Hosts(approved.to_vec());
            run_in(&*sandbox, &policy(script, &fixture.environment(), net))
        };
        let ran = ask("\"$TOOL\" __tool connect allowed.test:443");
        assert!(ran.ok() && ran.text.contains("tunnel: hello from the fake server"), "{ran:?}");
        for (authority, why) in [
            ("other.test:443", "not approved"),
            ("allowed.test:8443", "only port 443"),
            ("private.test:443", "private"),
            ("metadata.test:443", "private"),
            ("mapped.test:443", "private"),
        ] {
            let ran = ask(&format!("\"$TOOL\" __tool connect {authority}"));
            assert!(ran.text.contains("403") && ran.text.contains(why), "{authority}: {ran:?}");
        }
        // Any other port of this computer stays closed while the proxy's port is open.
        let script = format!("\"$TOOL\" __tool tcp {direct}");
        assert!(fixture.control(&script).ok(), "control");
        let ran = ask(&script);
        assert!(!ran.ok() && ran.text.contains("failed:"), "{ran:?}");

        // Another command, with no network, cannot use the proxy of this one.
        let port = ask("echo ${HTTPS_PROXY##*:}").text.trim().to_owned();
        let later = fixture.run(&format!("\"$TOOL\" __tool tcp 127.0.0.1:{port}"));
        assert!(!later.ok(), "{later:?}");
        // And it lives only as long as its command.
        #[cfg(target_os = "macos")]
        assert!(TcpStream::connect(format!("127.0.0.1:{port}")).is_err(), "the proxy outlived its command");
    }
}
