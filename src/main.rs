//! The construction site. `construction serve` runs the web server.

mod auth;
mod config;
mod db;
mod error;
mod feed;
mod http;
mod notes;
mod plan;
mod server;

#[cfg(test)]
mod tests;

use std::net::SocketAddr;

const USAGE: &str = "Commands:
    construction serve [--host H] [--port P]   run the site (default 0.0.0.0:8085)
    construction check                         check that the program starts (the Docker build runs this)
    construction version                       which version this is
    construction healthcheck [PORT]            exit 0 when the site answers (used by Docker)";

fn fail(message: &str) -> ! {
    eprintln!("{message}");
    std::process::exit(1);
}

fn healthcheck(port: &str) {
    use std::io::{Read, Write};
    let address = format!("127.0.0.1:{port}");
    let Ok(mut stream) = std::net::TcpStream::connect(&address) else { std::process::exit(1) };
    let timeout = Some(std::time::Duration::from_secs(3));
    let _ = stream.set_read_timeout(timeout);
    let _ = stream.set_write_timeout(timeout);
    let request = format!("GET /api/health HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n");
    if stream.write_all(request.as_bytes()).is_err() {
        std::process::exit(1);
    }
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer);
    std::process::exit(if answer.starts_with("HTTP/1.1 200") { 0 } else { 1 });
}

async fn shutdown() {
    use tokio::signal::unix::{signal, SignalKind};
    let mut terminate = signal(SignalKind::terminate()).expect("signal handler");
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {},
        _ = terminate.recv() => {},
    }
}

#[tokio::main]
async fn serve(host: String, port: u16) {
    if let Err(problem) = db::init_db() {
        fail(&format!("The database could not be opened: {problem}"));
    }
    let address: SocketAddr = format!("{host}:{port}").parse().unwrap_or_else(|_| fail("That address is not valid."));
    let listener = tokio::net::TcpListener::bind(address).await.unwrap_or_else(|p| fail(&format!("Cannot listen on {address}: {p}")));
    if let Err(problem) = axum::serve(listener, server::router()).with_graceful_shutdown(shutdown()).await {
        fail(&format!("The server stopped: {problem}"));
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("serve") => {
            let mut host = "0.0.0.0".to_string();
            let mut port: u16 = 8085;
            let mut rest = args[1..].iter();
            while let Some(flag) = rest.next() {
                match (flag.as_str(), rest.next()) {
                    ("--host", Some(value)) => host = value.clone(),
                    ("--port", Some(value)) => port = value.parse().unwrap_or_else(|_| fail("That port is not a number.")),
                    _ => fail(USAGE),
                }
            }
            serve(host, port)
        }
        Some("check") => {
            let conn = db::connect().ok();
            drop(conn);
            println!("ok");
        }
        Some("version") => println!("construction {}", env!("CARGO_PKG_VERSION")),
        Some("healthcheck") => healthcheck(args.get(1).map(String::as_str).unwrap_or("8085")),
        _ => fail(USAGE),
    }
}
