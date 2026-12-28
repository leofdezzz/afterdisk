//! Development only: serves the application service over local HTTP so the
//! interface can run in an ordinary browser with the real engine.
//!
//! cargo run -p afterdisk-app --example bridge   (then `pnpm dev`)

use afterdisk_app::Service;
use afterdisk_core::store::Store;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;

fn main() {
    let service = Arc::new(Service::new(Store::open_default().expect("open history")));
    service.set_notifier(|title, text| println!("notification: {title}: {text}"));
    service.sync_watch(false);
    let listener = TcpListener::bind("127.0.0.1:4877").expect("port 4877");
    println!("bridge ready");
    for stream in listener.incoming().flatten() {
        let service = service.clone();
        std::thread::spawn(move || {
            let _ = handle(&service, stream);
        });
    }
}

fn handle(service: &Service, stream: TcpStream) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let name = line.split(' ').nth(1).unwrap_or("").trim_start_matches("/rpc/").to_owned();
    let (mut length, mut trusted) = (0usize, false);
    loop {
        let mut h = String::new();
        reader.read_line(&mut h)?;
        let h = h.trim().to_ascii_lowercase();
        if h.is_empty() {
            break;
        }
        if let Some(v) = h.strip_prefix("content-length:") {
            length = v.trim().parse().unwrap_or(0);
        }
        // A custom header cannot be sent cross-origin without a preflight,
        // which this server never answers.
        trusted |= h == "x-afterdisk: 1";
    }
    let mut body = vec![0; length.min(1 << 20)];
    reader.read_exact(&mut body)?;
    let args = serde_json::from_slice(&body).unwrap_or_default();
    let (status, text) = if !trusted {
        ("403 Forbidden", "\"forbidden\"".to_owned())
    } else {
        match service.call(&name, args) {
            Ok(v) => ("200 OK", v.to_string()),
            Err(e) => ("400 Bad Request", serde_json::Value::from(e.to_string()).to_string()),
        }
    };
    write!(
        &stream,
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    )
}
