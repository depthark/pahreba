//! The only way out for an approved command: HTTP CONNECT to exact host names, port 443.
//! It runs inside `stayput` and lives as long as one command.

use std::{
    collections::HashMap,
    io::{self, Read, Write},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs},
    os::unix::net::{UnixListener, UnixStream},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use crate::address::is_public;

const MAX_HEADER: usize = 8 * 1024;
/// For one command. A guest runs for hours and asks for more, see [`Proxy::allow`].
const MAX_CONNECTIONS: usize = 64;
const WAIT: Duration = Duration::from_secs(20);
const PORT: u16 = 443;

/// How the proxy finds and reaches a host. Replaced only in tests.
pub trait Dialer: Send + Sync {
    /// # Errors
    /// When the name has no address.
    fn resolve(&self, host: &str) -> io::Result<Vec<IpAddr>>;
    /// # Errors
    /// When nothing answers.
    fn connect(&self, address: SocketAddr) -> io::Result<TcpStream>;
}

pub(crate) struct Internet;

impl Dialer for Internet {
    fn resolve(&self, host: &str) -> io::Result<Vec<IpAddr>> {
        Ok((host, PORT).to_socket_addrs()?.map(|address| address.ip()).collect())
    }

    fn connect(&self, address: SocketAddr) -> io::Result<TcpStream> {
        TcpStream::connect_timeout(&address, WAIT)
    }
}

/// A connection from the command, over TCP or a unix socket.
pub(crate) trait Conn: Read + Write + Send + 'static {
    fn duplicate(&self) -> io::Result<Self>
    where
        Self: Sized;
    fn close(&self, how: Shutdown);
    /// Blocking, with a time limit for reading the request.
    fn prepare(&self) -> io::Result<()>;
    /// A tunnel may be silent for long; the wall clock of the command ends it.
    fn wait_forever(&self) -> io::Result<()>;
}

macro_rules! conn {
    ($stream:ty) => {
        impl Conn for $stream {
            fn duplicate(&self) -> io::Result<Self> {
                self.try_clone()
            }
            fn close(&self, how: Shutdown) {
                // A connection that is already closed is what we want.
                let _ = self.shutdown(how);
            }
            fn prepare(&self) -> io::Result<()> {
                self.set_nonblocking(false)?;
                self.set_read_timeout(Some(WAIT))
            }
            fn wait_forever(&self) -> io::Result<()> {
                self.set_read_timeout(None)
            }
        }
    };
}
conn!(TcpStream);
conn!(UnixStream);

/// How to shut each live connection, by its number. A finished one leaves, or every connection
/// ever made would keep a file descriptor until the proxy goes.
type Closers = Mutex<HashMap<u64, Vec<Box<dyn Fn() + Send>>>>;

struct Shared {
    hosts: Vec<String>,
    dialer: Arc<dyn Dialer>,
    stopped: AtomicBool,
    open: AtomicUsize,
    limit: AtomicUsize,
    next: AtomicU64,
    closers: Closers,
}

pub(crate) struct Proxy {
    shared: Arc<Shared>,
    acceptors: Vec<JoinHandle<()>>,
}

impl Proxy {
    fn new(hosts: &[String], dialer: Arc<dyn Dialer>) -> Self {
        let shared = Shared {
            hosts: hosts.to_vec(),
            dialer,
            stopped: AtomicBool::new(false),
            open: AtomicUsize::new(0),
            limit: AtomicUsize::new(MAX_CONNECTIONS),
            next: AtomicU64::new(0),
            closers: Mutex::default(),
        };
        Self { shared: Arc::new(shared), acceptors: Vec::new() }
    }

    /// How many connections may be open at once.
    pub(crate) fn allow(&self, connections: usize) {
        self.shared.limit.store(connections, Ordering::SeqCst);
    }

    /// Listens on the same port of `127.0.0.1` and `::1`: the macOS profile allows `localhost`,
    /// which means both, so nobody else may hold the other one.
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    pub(crate) fn tcp(hosts: &[String], dialer: Arc<dyn Dialer>) -> io::Result<(Self, u16)> {
        let mut proxy = Self::new(hosts, dialer);
        for _ in 0..16 {
            let v4 = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
            let port = v4.local_addr()?.port();
            let Ok(v6) = TcpListener::bind((Ipv6Addr::LOCALHOST, port)) else { continue };
            for listener in [v4, v6] {
                listener.set_nonblocking(true)?;
                proxy.accept(move || listener.accept().map(|(stream, _)| stream));
            }
            return Ok((proxy, port));
        }
        Err(io::Error::other("no free port on both loopback addresses"))
    }

    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn unix(hosts: &[String], dialer: Arc<dyn Dialer>, path: &Path) -> io::Result<Self> {
        let mut proxy = Self::new(hosts, dialer);
        let listener = UnixListener::bind(path)?;
        listener.set_nonblocking(true)?;
        proxy.accept(move || listener.accept().map(|(stream, _)| stream));
        Ok(proxy)
    }

    fn accept<C: Conn>(&mut self, next: impl Fn() -> io::Result<C> + Send + 'static) {
        let shared = Arc::clone(&self.shared);
        self.acceptors.push(thread::spawn(move || {
            while !shared.stopped.load(Ordering::SeqCst) {
                let Ok(stream) = next() else {
                    thread::sleep(Duration::from_millis(5));
                    continue;
                };
                if shared.open.fetch_add(1, Ordering::SeqCst) >= shared.limit.load(Ordering::SeqCst) {
                    shared.open.fetch_sub(1, Ordering::SeqCst);
                    continue;
                }
                let shared = Arc::clone(&shared);
                thread::spawn(move || {
                    // The kept copy would hold the connection open, so it is closed for real.
                    let finished = stream.duplicate();
                    let id = shared.next.fetch_add(1, Ordering::Relaxed);
                    // A failed connection is the command's problem; it sees it as closed.
                    let _ = serve(&shared, id, stream);
                    if let Ok(mut closers) = shared.closers.lock() {
                        closers.remove(&id);
                    }
                    if let Ok(finished) = finished {
                        finished.close(Shutdown::Both);
                    }
                    shared.open.fetch_sub(1, Ordering::SeqCst);
                });
            }
        }));
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.shared.stopped.store(true, Ordering::SeqCst);
        for acceptor in self.acceptors.drain(..) {
            let _ = acceptor.join();
        }
        if let Ok(closers) = self.shared.closers.lock() {
            for close in closers.values().flatten() {
                close();
            }
        }
    }
}

fn remember<C: Conn>(shared: &Shared, id: u64, stream: &C) -> io::Result<()> {
    let copy = stream.duplicate()?;
    let mut closers = shared.closers.lock().map_err(|_| io::Error::other("lock"))?;
    // Under the lock: a proxy that is going away has already closed what it knew.
    if shared.stopped.load(Ordering::SeqCst) {
        return Err(io::Error::other("the proxy is stopping"));
    }
    closers.entry(id).or_default().push(Box::new(move || copy.close(Shutdown::Both)));
    Ok(())
}

fn serve<C: Conn>(shared: &Shared, id: u64, mut client: C) -> io::Result<()> {
    client.prepare()?;
    remember(shared, id, &client)?;
    let header = read_header(&mut client)?;
    let upstream = match target(shared, &header).and_then(|host| dial(shared, &host)) {
        Ok(stream) => stream,
        Err(why) => {
            return write!(client, "HTTP/1.1 403 Forbidden\r\nContent-Length: {}\r\n\r\n{why}", why.len());
        }
    };
    remember(shared, id, &upstream)?;
    client.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")?;
    relay(client, upstream)
}

/// Reads up to the empty line, one byte at a time so that nothing of the tunnel is taken.
fn read_header(client: &mut dyn Read) -> io::Result<String> {
    let mut header = Vec::new();
    let mut byte = [0];
    while !header.ends_with(b"\r\n\r\n") {
        if header.len() >= MAX_HEADER {
            return Err(io::ErrorKind::InvalidData.into());
        }
        client.read_exact(&mut byte)?;
        header.extend_from_slice(&byte);
    }
    String::from_utf8(header).map_err(|_| io::ErrorKind::InvalidData.into())
}

/// The approved host of `CONNECT host:443 HTTP/1.x`. The name must match byte for byte.
fn target(shared: &Shared, header: &str) -> Result<String, &'static str> {
    let line = header.lines().next().unwrap_or_default();
    let mut words = line.split(' ');
    let (Some("CONNECT"), Some(authority), Some("HTTP/1.1" | "HTTP/1.0"), None) =
        (words.next(), words.next(), words.next(), words.next())
    else {
        return Err("only CONNECT is allowed");
    };
    let host = authority.strip_suffix(":443").ok_or("only port 443 is allowed")?;
    shared.hosts.iter().find(|approved| *approved == host).cloned().ok_or("this host was not approved")
}

/// Resolves here, refuses the host if any of its addresses is not public, and connects to an
/// address that was checked.
fn dial(shared: &Shared, host: &str) -> Result<TcpStream, &'static str> {
    let addresses = shared.dialer.resolve(host).map_err(|_| "the host was not found")?;
    if !addresses.iter().all(|address| is_public(*address)) {
        return Err("the host has a local or private address");
    }
    addresses
        .into_iter()
        .find_map(|address| shared.dialer.connect(SocketAddr::new(address, PORT)).ok())
        .ok_or("the host did not answer")
}

fn relay<C: Conn>(client: C, upstream: TcpStream) -> io::Result<()> {
    client.wait_forever()?;
    upstream.wait_forever()?;
    let mut from_client = client.duplicate()?;
    let mut to_upstream = upstream.try_clone()?;
    let upload = thread::spawn(move || {
        let _ = io::copy(&mut from_client, &mut to_upstream);
        to_upstream.close(Shutdown::Write);
    });
    let mut to_client = client;
    let mut from_upstream = upstream;
    let _ = io::copy(&mut from_upstream, &mut to_client);
    to_client.close(Shutdown::Both);
    from_upstream.close(Shutdown::Both);
    let _ = upload.join();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixed(Vec<IpAddr>, Mutex<Vec<SocketAddr>>);

    impl Dialer for Fixed {
        fn resolve(&self, _: &str) -> io::Result<Vec<IpAddr>> {
            Ok(self.0.clone())
        }
        fn connect(&self, address: SocketAddr) -> io::Result<TcpStream> {
            self.1.lock().unwrap().push(address);
            Err(io::ErrorKind::ConnectionRefused.into())
        }
    }

    fn ask(addresses: &[&str], request: &str) -> (String, Vec<SocketAddr>) {
        let dialer = Arc::new(Fixed(addresses.iter().map(|a| a.parse().unwrap()).collect(), Mutex::default()));
        let (_proxy, port) = Proxy::tcp(&["ok.example".to_owned()], dialer.clone()).unwrap();
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut answer = String::new();
        let _ = stream.read_to_string(&mut answer);
        let tried = dialer.1.lock().unwrap().clone();
        (answer, tried)
    }

    /// Accepts and answers with a closed connection, like a server after one reply.
    struct Short(SocketAddr);

    impl Dialer for Short {
        fn resolve(&self, _: &str) -> io::Result<Vec<IpAddr>> {
            Ok(vec!["93.184.216.34".parse().unwrap()])
        }
        fn connect(&self, _: SocketAddr) -> io::Result<TcpStream> {
            TcpStream::connect(self.0)
        }
    }

    #[test]
    fn finished_connections_are_forgotten() {
        let server = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = server.local_addr().unwrap();
        thread::spawn(move || server.incoming().flatten().for_each(drop));
        let (proxy, port) = Proxy::tcp(&["ok.example".to_owned()], Arc::new(Short(address))).unwrap();
        let open = || std::fs::read_dir("/dev/fd").unwrap().count();
        let before = open();
        for _ in 0..500 {
            let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
            stream.write_all(b"CONNECT ok.example:443 HTTP/1.1\r\n\r\n").unwrap();
            let mut answer = String::new();
            let _ = stream.read_to_string(&mut answer);
            assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
        }
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while proxy.shared.open.load(Ordering::SeqCst) > 0 {
            assert!(std::time::Instant::now() < deadline, "connections stayed open");
            thread::sleep(Duration::from_millis(5));
        }
        assert!(proxy.shared.closers.lock().unwrap().is_empty());
        // Other tests open a few of their own; a leak here would be a thousand.
        assert!(open() < before + 200, "{before} then {}", open());
    }

    #[test]
    fn only_the_approved_host_on_443_and_only_public_addresses() {
        let public = ["93.184.216.34"];
        for (request, why) in [
            ("GET http://ok.example/ HTTP/1.1", "only CONNECT"),
            ("CONNECT ok.example:80 HTTP/1.1", "only port 443"),
            ("CONNECT evil.example:443 HTTP/1.1", "not approved"),
            ("CONNECT OK.example:443 HTTP/1.1", "not approved"),
            ("CONNECT ok.example.:443 HTTP/1.1", "not approved"),
            ("CONNECT ok.example.evil.example:443 HTTP/1.1", "not approved"),
            ("CONNECT 93.184.216.34:443 HTTP/1.1", "not approved"),
        ] {
            let (answer, tried) = ask(&public, &format!("{request}\r\n\r\n"));
            assert!(answer.starts_with("HTTP/1.1 403") && answer.contains(why), "{request}: {answer}");
            assert!(tried.is_empty(), "{request}");
        }
        for addresses in [&["127.0.0.1"][..], &["93.184.216.34", "169.254.169.254"], &["::ffff:10.0.0.1"]] {
            let (answer, tried) = ask(addresses, "CONNECT ok.example:443 HTTP/1.1\r\n\r\n");
            assert!(answer.contains("private"), "{addresses:?}: {answer}");
            assert!(tried.is_empty(), "{addresses:?}");
        }
        let (answer, tried) = ask(&public, "CONNECT ok.example:443 HTTP/1.1\r\n\r\n");
        assert!(answer.contains("did not answer"), "{answer}");
        assert_eq!(tried, ["93.184.216.34:443".parse().unwrap()]);
    }
}
