//! The app's resources followed end to end: a real MCP client subscribes (with
//! `resources/subscribe`, and with `subscriptions/listen`), the app's stand-in sends another
//! state of what a resource follows, and the client hears `notifications/resources/updated` for
//! that resource, whose read answers the state kept; after the app restarts, the server follows
//! them again by itself.

#![cfg(unix)]

#[cfg(test)]
pub mod common;

use common::{App, HEARING, answering, call, connect, folder, legacy, next, relay, scratch};
use koyo_app_api::ops::app::AppStatus;
use koyo_app_api::ops::project::ProjectList;
use koyo_app_api::ops::settings::SettingsGet;
use koyo_app_api::ops::tab::TabList;
use koyo_app_api::stand_in::Heard;
use rmcp::model::{
    ProtocolVersion, ReadResourceRequestParams, ServerNotification, SubscriptionFilter,
};
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn a_subscribed_resource_hears_its_own_changes_and_reads_what_was_sent() {
    let dir = scratch("push");
    let folder = folder(&dir);
    let app = App::start(&folder, answering());
    let (session, mut updates) =
        connect(relay(&dir, &folder, None), ProtocolVersion::V_2025_11_25).await;

    legacy(&session, "koyo://projects", true).await;
    assert_eq!(app.next_follow(), "project_list");
    app.push::<ProjectList>();
    assert_eq!(next(&mut updates).await, "koyo://projects");

    legacy(&session, "koyo://tabs", true).await;
    assert_eq!(app.next_follow(), "tab_list");
    app.push::<TabList>();
    assert_eq!(next(&mut updates).await, "koyo://tabs");
    let read = session.peer().read_resource(ReadResourceRequestParams::new("koyo://tabs")).await;
    assert!(read.is_ok(), "{read:?}");
    assert!(app.nothing_asked(), "the read answered from the state kept");

    legacy(&session, "koyo://projects", false).await;
    app.push::<ProjectList>();
    app.push::<TabList>();
    assert_eq!(next(&mut updates).await, "koyo://tabs");
    let result = call(&session, "app_status", json!({})).await;
    assert_eq!(result.is_error, Some(false), "{result:?}");
    assert!(updates.try_recv().is_err(), "nothing more was said");
}

#[tokio::test(flavor = "multi_thread")]
async fn subscriptions_listen_hears_the_topic() {
    let dir = scratch("listen");
    let folder = folder(&dir);
    let app = App::start(&folder, answering());
    let (session, _) = connect(relay(&dir, &folder, None), ProtocolVersion::V_2026_07_28).await;

    let filter = SubscriptionFilter::builder()
        .resource_subscriptions(["koyo://settings", "koyo://nothing"])
        .build();
    let mut listening = session.peer().listen(filter).await.unwrap();
    assert_eq!(
        listening.acknowledged().resource_subscriptions,
        Some(vec!["koyo://settings".to_owned()]),
        "only resources that exist are accepted"
    );
    assert_eq!(app.next_follow(), "settings_get");

    app.push::<SettingsGet>();
    let notification = tokio::time::timeout(HEARING, listening.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let ServerNotification::ResourceUpdatedNotification(updated) = notification else {
        panic!("an update: {notification:?}");
    };
    assert_eq!(updated.params.uri, "koyo://settings");
}

#[tokio::test(flavor = "multi_thread")]
async fn subscriptions_follow_the_app_again_after_it_restarts() {
    let dir = scratch("restart");
    let folder = folder(&dir);
    let first = App::start(&folder, answering());
    let (session, mut updates) =
        connect(relay(&dir, &folder, None), ProtocolVersion::V_2025_11_25).await;
    legacy(&session, "koyo://app", true).await;
    assert_eq!(first.next_follow(), "app_status");

    first.stop();
    let second = App::start(&folder, answering());
    let Heard::Open(introduction) = second.next() else {
        panic!("the relay connected again");
    };
    assert_eq!(introduction.client.name, common::CLIENT);
    assert_eq!(second.next_follow(), "app_status");
    assert_eq!(next(&mut updates).await, "koyo://app");

    second.push::<AppStatus>();
    assert_eq!(next(&mut updates).await, "koyo://app");
    let result = call(&session, "app_status", json!({})).await;
    assert_eq!(result.is_error, Some(false), "{result:?}");
    assert_eq!(second.next_call().operation, "app_status");
}
