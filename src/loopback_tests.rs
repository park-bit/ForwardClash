use super::*;
use std::net::{SocketAddr, TcpStream};

fn upload(addr: SocketAddr, token: &str, options: &str, bytes: &[u8]) -> (u16, Value) {
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    write!(stream, "POST /api/upload?name=photo.jpg&{options} HTTP/1.1\r\nHost: localhost\r\nX-Token: {token}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len()).unwrap();
    stream.write_all(bytes).unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    let (headers, body) = response.split_once("\r\n\r\n").unwrap();
    let status = headers.split_whitespace().nth(1).unwrap().parse().unwrap();
    (status, serde_json::from_str(body).unwrap())
}

#[test]
fn phone_resumes_on_new_connection_and_backs_up_finished_file() {
    let root = std::env::temp_dir().join(format!("fc-loopback-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let server = Server::http(("127.0.0.1", 0)).unwrap();
    let addr = server.server_addr().to_ip().unwrap();
    let token = "loopback-test-key";
    let backup = root.join("backup");
    let inbox = root.join("received");
    let state = state::StateHub::load(root.clone());
    state.update_prefs(&json!({"photoBackupDir": backup}));
    let app = App {
        token: token.into(),
        port: addr.port(),
        lan_ip: addr.ip().to_string(),
        clipboard: Mutex::new(None),
        system: Mutex::new(sysinfo::System::new()),
        inbox: inbox.clone(),
        outbox: root.join("send"),
        data_dir: root.clone(),
        phone_ip: Mutex::new(None),
        devices: devices::DeviceHub::default(),
        state,
        localsend: localsend::LocalSendHub::new(token),
    };
    let worker = std::thread::spawn(move || {
        for _ in 0..4 {
            let request = server
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap();
            handle(&app, request);
        }
    });
    assert_eq!(
        upload(addr, "unknown", "id=part&final=false", b"abc").0,
        401
    );
    let (status, partial) = upload(addr, token, "id=part&final=false", b"abc");
    assert_eq!(status, 200);
    assert_eq!(partial["written"], 3);
    assert!(!inbox.join("photo.jpg").exists());
    assert_eq!(upload(addr, token, "id=part&offset=9", b"def").0, 409);
    let (status, saved) = upload(addr, token, "id=part&offset=3&backup=1", b"def");
    assert_eq!(status, 200);
    assert_eq!(saved["size"], 6);
    worker.join().unwrap();
    assert_eq!(std::fs::read(inbox.join("photo.jpg")).unwrap(), b"abcdef");
    let bucket = std::fs::read_dir(backup).unwrap().next().unwrap().unwrap();
    assert_eq!(
        std::fs::read(bucket.path().join("photo.jpg")).unwrap(),
        b"abcdef"
    );
    std::fs::remove_dir_all(root).unwrap();
}
