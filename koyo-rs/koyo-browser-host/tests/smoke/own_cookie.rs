//! An app-owned page opened with a cookie (`AppRequest::Own`) carries that cookie on its very
//! first request without an intermediate blank page or `DevTools` call, and its title changes
//! emit no page or session churn.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use koyo_browser_ipc::{AppRequest, HostEvent, OwnCookie};

use crate::support::{Session, VIEWPORT, close, evaluate, launch};

/// Serves `/workbench` once per connection, answering `authenticated` only when the request
/// carries `Cookie: code-server-session=<secret>`.
fn serve(secret: &'static str) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let authed = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&authed);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut buf = [0u8; 4096];
            let read = stream.read(&mut buf).unwrap_or(0);
            let request = String::from_utf8_lossy(&buf[..read]);
            let want = format!("code-server-session={secret}");
            let ok = request.lines().any(|line| {
                line.to_ascii_lowercase().starts_with("cookie:") && line.contains(&want)
            });
            let (status, body) = if ok {
                seen.fetch_add(1, Ordering::Relaxed);
                ("200 OK", "<title>Editor</title><body id=\"ok\">authenticated</body>")
            } else {
                ("401 Unauthorized", "<body id=\"ok\">denied</body>")
            };
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
    (format!("http://127.0.0.1:{port}/"), authed)
}

#[test]
#[ignore = "Needs a packaged browser engine; see the module docs"]
fn an_owned_page_sends_its_cookie_on_first_request_and_skips_title_churn() {
    let (base, authed) = serve("test-secret-42");
    let url = format!("{base}workbench");
    let launch = launch("own-cookie");
    let mut session = Session::start(&launch);
    let cookie = OwnCookie {
        url: base,
        name: "code-server-session".into(),
        value: "test-secret-42".into(),
    };

    for pane in [1_u64, 2_u64] {
        session
            .host
            .send(&AppRequest::Own {
                pane,
                base: 0xFF1A_1A1A,
                cookie: Some(cookie.clone()),
            })
            .expect("own");
        session
            .host
            .send(&AppRequest::Open {
                pane,
                url: url.clone(),
                viewport: VIEWPORT,
                profile: "koyo-editor".into(),
            })
            .expect("open");
        session.wait("the owned page to load", |event| {
            matches!(event, HostEvent::Page { pane: p, state } if *p == pane && state.url == url && !state.loading)
        });
    }

    assert!(
        authed.load(Ordering::Relaxed) >= 2,
        "both panes authenticated on their first request"
    );
    let text = evaluate(&mut session, "document.getElementById('ok').textContent");
    assert_eq!(text, "authenticated");

    let accounts = evaluate(
        &mut session,
        "new Promise((resolve) => { \
            const req = indexedDB.open('vscode-web-state-db-global'); \
            req.onerror = () => resolve('open-error'); \
            req.onsuccess = () => { \
                const db = req.result; \
                if (!db.objectStoreNames.contains('ItemTable')) { db.close(); resolve('missing-store'); return; } \
                const tx = db.transaction('ItemTable', 'readonly'); \
                const got = tx.objectStore('ItemTable').get('workbench.activity.showAccounts'); \
                got.onsuccess = () => { db.close(); resolve(got.result ?? 'unset'); }; \
                got.onerror = () => { db.close(); resolve('get-error'); }; \
            }; \
        })",
    );
    assert_eq!(accounts, "false", "Accounts activity icon hidden by default");

    let _ = evaluate(&mut session, "document.title = '● edited.rs'; true");
    let deadline = Instant::now() + Duration::from_millis(500);
    let churned = session.pump(deadline, |event| {
        matches!(
            event,
            HostEvent::Page { pane: 1, .. } | HostEvent::Session { pane: 1, .. }
        )
    });
    assert!(!churned, "title change on an owned page emitted page or session churn");

    close(session, &launch);
}
