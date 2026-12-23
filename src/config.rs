//! Settings, from environment variables (see docker-compose.yml).
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::LazyLock;

fn env(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.to_string())
}

pub static STATIC_DIR: LazyLock<PathBuf> = LazyLock::new(|| PathBuf::from(env("CONSTRUCTION_STATIC", "static")));
pub static DATA_DIR: LazyLock<PathBuf> = LazyLock::new(|| PathBuf::from(env("CONSTRUCTION_DATA", "/data")));
pub static DB_PATH: LazyLock<PathBuf> = LazyLock::new(|| DATA_DIR.join("construction.db"));
pub static PUBLIC_HOST: LazyLock<String> = LazyLock::new(|| env("CONSTRUCTION_HOST", "construction.bonhage.nl"));
pub static NOTES_PUBLIC_URL: LazyLock<String> = LazyLock::new(|| env("CONSTRUCTION_NOTES_PUBLIC_URL", "https://notes.bonhage.nl"));
pub static AUTHELIA_URL: LazyLock<String> = LazyLock::new(|| env("CONSTRUCTION_AUTHELIA_URL", "http://authelia:9091"));
/// The notes app inside the Docker network. Empty = not set up.
pub static NOTES_URL: LazyLock<String> = LazyLock::new(|| env("CONSTRUCTION_NOTES_URL", "").trim_end_matches('/').to_string());
/// The secret the dashboard, the notes app and this app share. Shorter than 16 characters = the connections are off.
pub static KEY: LazyLock<String> = LazyLock::new(|| {
    let key = env("CONSTRUCTION_KEY", "").trim().to_string();
    if key.len() < 16 { String::new() } else { key }
});
/// "off" exists only for developing the pages on your own computer and for the tests.
pub static AUTH_OFF: LazyLock<bool> = LazyLock::new(|| env("CONSTRUCTION_AUTH", "authelia") == "off");
pub static AUTH_CACHE_SECONDS: LazyLock<u64> =
    LazyLock::new(|| env("CONSTRUCTION_AUTH_CACHE_SECONDS", "30").parse().unwrap_or(30));
pub static ALLOWED_USERS: LazyLock<HashSet<String>> = LazyLock::new(|| {
    env("CONSTRUCTION_ALLOWED_USERS", "").split(',').map(|n| n.trim().to_lowercase()).filter(|n| !n.is_empty()).collect()
});
