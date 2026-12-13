//! Cookies set on a profile's request context before an app-owned page opens
//! ([`koyo_browser_ipc::AppRequest::Own`]): put straight into Chromium's cookie store through
//! CEF's `CookieManager` once the profile's context is ready, avoiding an intermediate blank
//! navigation and a `DevTools` protocol round-trip. Once set on a profile, the same cookie is
//! remembered until the profile is cleared, so further panes on the same server open at once.

use std::cell::RefCell;
use std::collections::HashMap;
use std::os::raw::c_int;
use std::sync::atomic::{AtomicU64, Ordering};

use cef::{
    Cookie, CookieSameSite, ImplCookieManager, ImplRequestContext, ImplSetCookieCallback,
    RequestContext, SetCookieCallback, WrapSetCookieCallback, rc::Rc, wrap_set_cookie_callback,
};
use koyo_browser_ipc::{OwnCookie, PaneId};

use super::queue::{Queued, enqueue};
use super::with;

struct Pending {
    pane: PaneId,
    url: String,
    profile: String,
    context: RequestContext,
    cookie: OwnCookie,
    generation: u32,
}

thread_local! {
    static PENDING: RefCell<HashMap<u64, Pending>> = RefCell::new(HashMap::new());
}

static NEXT_TOKEN: AtomicU64 = AtomicU64::new(1);

wrap_set_cookie_callback! {
    struct CookieSet {
        token: u64,
    }

    impl SetCookieCallback {
        fn on_complete(&self, success: c_int) {
            enqueue(Queued::CookieSet {
                token: self.token,
                ok: success != 0,
            });
        }
    }
}

/// Whether `cookie` is already set on `profile` in the current generation.
pub(crate) fn has(profile: &str, cookie: &OwnCookie) -> bool {
    with(|host| {
        host.cookies
            .get(profile)
            .is_some_and(|list| list.contains(cookie))
    }) == Some(true)
}

/// Sets `cookie` on `context`'s cookie manager and opens `pane` at `url` once Chromium reports
/// the cookie is stored.
pub(crate) fn set_and_open(
    pane: PaneId,
    url: String,
    profile: String,
    context: RequestContext,
    cookie: OwnCookie,
) {
    let Some(generation) = with(|host| (!host.shutting_down).then_some(host.generation)).flatten()
    else {
        return;
    };
    let Some(manager) = context.cookie_manager(None) else {
        fail(pane);
        return;
    };
    let raw = Cookie {
        name: cookie.name.as_str().into(),
        value: cookie.value.as_str().into(),
        path: "/".into(),
        httponly: 1,
        same_site: CookieSameSite::LAX_MODE,
        ..Cookie::default()
    };
    let target = cookie.url.clone();
    let token = NEXT_TOKEN.fetch_add(1, Ordering::Relaxed);
    PENDING.with(|pending| {
        pending.borrow_mut().insert(
            token,
            Pending {
                pane,
                url,
                profile,
                context,
                cookie,
                generation,
            },
        );
    });
    let mut done = CookieSet::new(token);
    if manager.set_cookie(Some(&target.as_str().into()), Some(&raw), Some(&mut done)) == 0 {
        PENDING.with(|pending| pending.borrow_mut().remove(&token));
        fail(pane);
    }
}

/// Finishes a cookie write queued by [`set_and_open`] on CEF's UI thread.
pub(super) fn finished(token: u64, ok: bool) {
    let Some(pending) = PENDING.with(|list| list.borrow_mut().remove(&token)) else {
        return;
    };
    let still_open = with(|host| {
        !host.shutting_down
            && host.generation == pending.generation
            && host.panes.contains_key(&pending.pane)
    }) == Some(true);
    if !still_open {
        return;
    }
    if !ok {
        fail(pending.pane);
        return;
    }
    with(|host| {
        let kept = host.cookies.entry(pending.profile).or_default();
        if !kept.contains(&pending.cookie) {
            kept.push(pending.cookie);
        }
    });
    crate::native::make(pending.pane, &pending.url, Some(pending.context));
}

/// Drops pending cookie writes when profiles are cleared or CEF stops.
pub(crate) fn clear() {
    PENDING.with(|list| list.borrow_mut().clear());
}

fn fail(pane: PaneId) {
    crate::native::closed(pane);
    crate::host::failed_to_open(pane, false);
}
