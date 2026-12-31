//! A paired device cannot start work in the folders of Pahreba itself. Found by the attacker of round 2.
#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used, reason = "a failed step must fail the test")]
#![allow(unsafe_code, reason = "the test ends a process of its own")]
#![cfg(unix)]

use std::{net::SocketAddr, path::Path, sync::Arc, thread, time::Duration};

use pahreba_contracts::gateway::{FromGateway, GATEWAY, Reply, Right, Start, ToGateway};
use pahreba_gateway::{Devices, Gateway, Launcher, Options};
use tungstenite::{Message, WebSocket, client::IntoClientRequest};

struct NoLauncher;

impl Launcher for NoLauncher {
    fn start(&self, _: Start, folder: &Path, _: Option<&str>, _: bool) -> Result<String, String> {
        Ok(format!("granted:{}", folder.display()))
    }
}

fn client(address: SocketAddr) -> WebSocket<std::net::TcpStream> {
    let mut request = format!("ws://{address}/v1").into_client_request().unwrap();
    request.headers_mut().insert("host", address.to_string().parse().unwrap());
    request.headers_mut().insert("origin", format!("http://{address}").parse().unwrap());
    let stream = std::net::TcpStream::connect(address).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    tungstenite::client(request, stream).unwrap().0
}

fn send(socket: &mut WebSocket<std::net::TcpStream>, message: &ToGateway) {
    socket.send(Message::text(serde_json::to_string(message).unwrap())).unwrap();
}

fn next(socket: &mut WebSocket<std::net::TcpStream>) -> FromGateway {
    loop {
        if let Message::Text(text) = socket.read().unwrap() {
            return serde_json::from_str(&text).unwrap();
        }
    }
}

#[test]
fn work_cannot_start_in_pahrebas_own_folders() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join(".pahreba");
    let sessions = home.join("sessions");
    let gateway_folder = home.join("gateway");
    std::fs::create_dir_all(&sessions).unwrap();

    let mut options = Options::new(gateway_folder.clone(), sessions.clone());
    options.computer = "attacker test".into();
    let devices = Devices::open(&gateway_folder).unwrap();
    let code = devices.pair("phone", Right::Work).unwrap();
    let paired = devices.redeem(&code).unwrap();

    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let (address_tx, address_rx) = std::sync::mpsc::channel();
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let handle = thread::spawn(move || {
        runtime.block_on(async {
            let gateway = Gateway::bind(options, Arc::new(NoLauncher)).await.unwrap();
            address_tx.send(gateway.address()).unwrap();
            gateway.run(async move { drop(stop_rx.await) }).await.unwrap();
        });
    });
    let address = address_rx.recv_timeout(Duration::from_secs(10)).unwrap();

    let mut socket = client(address);
    send(&mut socket, &ToGateway::Enter { v: GATEWAY, token: paired.token });
    assert!(matches!(next(&mut socket), FromGateway::Welcome { .. }));

    let project = root.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    let mut started = Vec::new();
    for (request, folder) in [&home, &sessions, &gateway_folder, &project].into_iter().enumerate() {
        let request = request as u64;
        let what = Start::Task { text: "hello".into(), model: None };
        let folder = folder.to_str().unwrap().to_owned();
        send(&mut socket, &ToGateway::Start { request, what, folder, name: None, worktree: false });
        started.push(loop {
            match next(&mut socket) {
                FromGateway::Reply { request: of, reply } if of == request => {
                    break matches!(reply, Reply::Started { .. });
                }
                _ => {}
            }
        });
    }

    let _ = stop_tx.send(());
    handle.join().unwrap();

    assert_eq!(started, [false, false, false, true]);
}
