//! Checks that a request comes from somebody who is signed in at Authelia.
//!
//! Caddy already asks Authelia before it passes a request on. This is a second check inside the construction app itself. It matters
//! because the construction app shares a Docker network with other apps: if one of those apps were ever taken over, it could talk to
//! the construction app directly and skip Caddy. Without a valid Authelia session cookie it still gets a 401 here.
//!
//! The app never trusts the "Remote-User" headers of the request it receives. It asks Authelia and uses the answer. If Authelia
//! cannot be reached, nobody gets in (the app "fails closed").

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::extract::Request;
use axum::http::{header, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use sha2::{Digest, Sha256};

use crate::error::error_response;
use crate::{config, http};

const FORWARD_AUTH_PATH: &str = "/api/authz/forward-auth";
const CACHE_SIZE: usize = 256;

#[derive(Clone, Debug)]
pub struct Identity {
    pub user: String,
    pub name: String,
    #[allow(dead_code)]
    pub email: String,
    #[allow(dead_code)]
    pub groups: Vec<String>,
}

fn dev_identity() -> Identity {
    Identity { user: "developer".into(), name: "Developer".into(), email: String::new(), groups: vec![] }
}

pub enum Answer {
    Yes(Identity),
    No,
    Unavailable,
}

type Cache = HashMap<[u8; 32], (Instant, Identity)>;
static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

/// One blocking question to Authelia.
fn ask(cookie: &str) -> Answer {
    let url = format!("{}{}", config::AUTHELIA_URL.trim_end_matches('/'), FORWARD_AUTH_PATH);
    let Some(target) = http::split_url(&url) else { return Answer::Unavailable };
    let headers = [
        ("Cookie", cookie.to_string()),
        // Fixed on purpose: we ask "is this session valid for the construction app", not about whatever address the visitor claims.
        ("X-Forwarded-Method", "GET".to_string()),
        ("X-Forwarded-Proto", "https".to_string()),
        ("X-Forwarded-Host", config::PUBLIC_HOST.clone()),
        ("X-Forwarded-Uri", "/".to_string()),
    ];
    let Ok((status, reply, _)) = http::simple_request(&target, "GET", &headers, b"", Duration::from_secs(5), 1024 * 1024) else {
        return Answer::Unavailable;
    };
    if status >= 500 {
        return Answer::Unavailable;
    }
    if status != 200 {
        return Answer::No; // 401, 403 and redirects to the login page all mean "not signed in"
    }
    let get = |name: &str| reply.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.clone()).unwrap_or_default();
    let user = get("Remote-User");
    if user.is_empty() {
        return Answer::Unavailable; // Authelia said yes but did not say who
    }
    let name = get("Remote-Name");
    Answer::Yes(Identity {
        name: if name.is_empty() { user.clone() } else { name },
        email: get("Remote-Email"),
        groups: get("Remote-Groups").split(',').map(|g| g.trim().to_string()).filter(|g| !g.is_empty()).collect(),
        user,
    })
}

/// Who is signed in with this Cookie header? Only a "yes" is remembered, so a failure is asked again next time.
pub async fn identify(cookie: String) -> Answer {
    if cookie.is_empty() {
        return Answer::No;
    }
    let key: [u8; 32] = Sha256::digest(cookie.as_bytes()).into();
    let now = Instant::now();
    if let Some((until, identity)) = CACHE.lock().unwrap().as_ref().and_then(|c| c.get(&key)).cloned() {
        if until > now {
            return Answer::Yes(identity);
        }
    }
    let answer = tokio::task::spawn_blocking(move || ask(&cookie)).await.unwrap_or(Answer::Unavailable);
    if let Answer::Yes(identity) = &answer {
        let mut guard = CACHE.lock().unwrap();
        let cache = guard.get_or_insert_with(HashMap::new);
        if cache.len() >= CACHE_SIZE {
            cache.retain(|_, v| v.0 > now);
            if cache.len() >= CACHE_SIZE {
                cache.clear();
            }
        }
        cache.insert(key, (now + Duration::from_secs(*config::AUTH_CACHE_SECONDS), identity.clone()));
    }
    answer
}

/// Lets a request through only if Authelia says it comes from a signed-in user. Only /api/health is public (the Docker
/// health check has no cookie; it only says "ok").
pub async fn middleware(mut request: Request, next: Next) -> Response {
    if request.uri().path() == "/api/health" {
        return next.run(request).await;
    }
    let identity = if *config::AUTH_OFF {
        dev_identity()
    } else {
        let cookie = request
            .headers()
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .collect::<Vec<_>>()
            .join("; ");
        match identify(cookie).await {
            Answer::Yes(identity) => identity,
            Answer::No => return error_response("Please sign in.", StatusCode::UNAUTHORIZED),
            Answer::Unavailable => {
                return error_response("The sign-in service is not available. Try again in a minute.", StatusCode::SERVICE_UNAVAILABLE)
            }
        }
    };
    let allowed = &*config::ALLOWED_USERS;
    if !allowed.is_empty() && !allowed.contains(&identity.user.to_lowercase()) {
        // Signed in at Authelia, but not one of the people this app is for.
        return error_response("You do not have access to this page.", StatusCode::FORBIDDEN).into_response();
    }
    request.extensions_mut().insert(identity);
    next.run(request).await
}
