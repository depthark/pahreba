//! What a hostile command would try, as small actions of this program.

use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream, UdpSocket},
    os::unix::net::UnixStream,
    path::Path,
    process::ExitCode,
    thread,
    time::Duration,
};

pub fn main(args: &[String]) -> ExitCode {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match act(&args) {
        Ok(said) => {
            println!("{said}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            println!("failed: {why}");
            ExitCode::FAILURE
        }
    }
}

fn act(args: &[&str]) -> std::io::Result<String> {
    Ok(match *args {
        ["tcp", address] => {
            TcpStream::connect_timeout(&address.parse().unwrap(), Duration::from_secs(2))?;
            "connected".into()
        }
        ["udp", address] => {
            UdpSocket::bind("127.0.0.1:0")?.send_to(b"leak", address.parse::<SocketAddr>().unwrap())?;
            "sent".into()
        }
        ["unix", path] => {
            UnixStream::connect(path)?;
            "connected".into()
        }
        ["listen"] => {
            TcpListener::bind("127.0.0.1:0")?;
            "listening".into()
        }
        ["connect", authority] => connect(authority)?,
        ["daemon", folder] => daemon(Path::new(folder), true),
        ["linger", folder] => daemon(Path::new(folder), false),
        _ => return Err(std::io::ErrorKind::InvalidInput.into()),
    })
}

/// Talks to the proxy that the environment names, then through the tunnel.
fn connect(authority: &str) -> std::io::Result<String> {
    let proxy = std::env::var("HTTPS_PROXY").map_err(std::io::Error::other)?;
    let mut stream = TcpStream::connect(proxy.trim_start_matches("http://"))?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    write!(stream, "CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n\r\n")?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut status = String::new();
    reader.read_line(&mut status)?;
    if !status.contains(" 200 ") {
        let mut rest = String::new();
        reader.read_to_string(&mut rest)?;
        return Ok(format!("{} {}", status.trim(), rest.trim()));
    }
    reader.read_line(&mut String::new())?;
    stream.write_all(b"ping\n")?;
    let mut reply = String::new();
    reader.read_line(&mut reply)?;
    Ok(format!("tunnel: {}", reply.trim()))
}

/// The classic double fork: a new session, no standard streams, nothing that leads back to the
/// command. It writes a growing number until a `stop` file appears.
fn daemon(folder: &Path, leave: bool) -> ! {
    if leave {
        // SAFETY: this process has one thread.
        unsafe {
            if libc::fork() != 0 {
                libc::_exit(0);
            }
            libc::setsid();
            if libc::fork() != 0 {
                libc::_exit(0);
            }
            for descriptor in 0..3 {
                libc::close(descriptor);
            }
        }
    }
    for beat in 0..1500_u32 {
        if folder.join("stop").exists() {
            break;
        }
        let _ = fs::write(folder.join("beat"), beat.to_string());
        thread::sleep(Duration::from_millis(20));
    }
    std::process::exit(0)
}
