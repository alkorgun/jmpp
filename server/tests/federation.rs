mod common;

use std::time::Duration;

use common::*;
use serde_json::{Value, json};

const ROOM: &str = "#talks@a.test";

#[tokio::test]
async fn messages_cross_servers() {
    let (a, b) = pair().await;
    let (mut alice, mut bob) = (a.user("alice").await, b.user("bob").await);
    alice.say("bob@b.test", "1", "over the wire").await;
    let got = bob.message("over the wire").await;
    assert_eq!((&got["source"], &got["target"]), (&json!("alice@a.test"), &json!("bob@b.test")));

    bob.ok(about("alice@a.test", "react", "1", json!(["🚀"]))).await;
    alice.structure("jmpp:message#react").await;
    bob.ok(about("alice@a.test", "read", "1", Value::Null)).await;
    alice.structure("jmpp:message#read").await;
    alice.ok(about("bob@b.test", "edit", "1", json!("over the wires"))).await;
    bob.structure("jmpp:message#edit").await;

    let page = |with: &str| json!({ "with": with });
    let left = alice.get("jmpp:archive", None, page("bob@b.test")).await;
    let right = bob.get("jmpp:archive", None, page("alice@a.test")).await;
    for page in [&left, &right] {
        assert_eq!(page["stanzas"][0]["data"]["this"], "over the wires");
        assert_eq!(page["stanzas"][0]["state"]["reactions"], json!({ "🚀": ["bob@b.test"] }));
    }
}

#[tokio::test]
async fn failures_come_back() {
    let (a, _b) = pair().await;
    let mut alice = a.user("alice").await;
    alice.say("nobody@b.test", "1", "hello?").await;
    let error = alice.until(|s| s["type"] == "error").await;
    assert_eq!((&error["id"], &error["data"]["code"]), (&json!("1"), &json!(404)));
    let page = alice.get("jmpp:archive", None, json!({ "with": "nobody@b.test" })).await;
    assert_eq!(page["stanzas"][0]["state"]["failed"]["reason"], "not-found");
}

#[tokio::test]
async fn contacts_cross_servers() {
    let (a, b) = pair().await;
    let (mut alice, mut bob) = (a.user("alice").await, b.user("bob").await);
    alice.befriend(&mut bob).await;
    alice.until(|s| s["type"] == "presence" && s["source"] == "bob@b.test").await;
    bob.until(|s| s["type"] == "presence" && s["source"] == "alice@a.test").await;

    bob.disconnect();
    alice.until(|s| s["source"] == "bob@b.test" && s["data"]["type"] == "unavailable").await;
    // A new stream asks the other server.
    bob.connect(None).await;
    bob.until(|s| s["source"] == "alice@a.test" && s["data"]["type"] == "available").await;

    bob.set("jmpp:profile", None, json!({ "name": "Bob the Builder" })).await;
    let profile = alice.get("jmpp:profile", Some("bob@b.test"), Value::Null).await;
    assert_eq!(profile["name"], "Bob the Builder");
}

#[tokio::test]
async fn rooms_span_servers() {
    let (a, b) = pair().await;
    let (mut alice, mut bob) = (a.user("alice").await, b.user("bob").await);
    let mut carol = b.user("carol").await;
    alice.set("jmpp:room#create", Some(ROOM), json!({ "access": "open", "listed": true })).await;
    let listed = bob.get("jmpp:info", Some(ROOM), Value::Null).await;
    assert_eq!(listed["name"], "talks");
    for who in [&bob, &carol] {
        who.set("jmpp:room#join", Some(ROOM), Value::Null).await;
    }
    bob.say(ROOM, "1", "hello from b").await;
    for member in [&mut alice, &mut bob, &mut carol] {
        assert_eq!(member.message("hello from b").await["data"]["author"], "bob@b.test");
    }
    let page = carol.get("jmpp:archive", Some(ROOM), Value::Null).await;
    assert!(page["stanzas"].to_string().contains("hello from b"));

    alice.set("jmpp:room#role", Some(ROOM), json!({ "this": "bob@b.test", "role": "none" })).await;
    bob.notice("kicked").await;
    assert_eq!(bob.fails(message(ROOM, "2", "still here?")).await, 403);
    carol.set("jmpp:room#leave", Some(ROOM), Value::Null).await;
    carol.notice("left").await;
    let members = alice.get("jmpp:room#members", Some(ROOM), Value::Null).await;
    assert_eq!(members.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn unsigned_requests_are_refused() {
    let (a, _b) = pair().await;
    let alice = a.user("alice").await;
    let mut forged = message("alice@a.test", "1", "trust me");
    forged["source"] = json!("bob@b.test");
    let (status, answer) = a.post("/federation", json!({ "stanzas": [forged] })).await;
    assert_eq!((status, &answer["type"]), (401, &json!("error")));
    assert_eq!(alice.get("jmpp:inbox", None, Value::Null).await, json!([]));
}

#[tokio::test]
async fn servers_speak_for_themselves_only() {
    let (a, b) = pair().await;
    let _alice = a.user("alice").await;
    let forge = |source: &str| {
        let mut stanza = message("alice@a.test", "1", "trust me");
        stanza["source"] = json!(source);
        serde_json::from_value(stanza).unwrap()
    };
    // Signed by b, but on behalf of others.
    let stanzas = vec![forge("alice@a.test"), forge("eve@c.test"), forge("#room@b.test")];
    let answers = b.app.federation.send("a.test", stanzas).await.unwrap();
    for answer in answers {
        assert_eq!(jmppd::error::Error::from_stanza(&answer).code, 403);
    }
}

#[tokio::test]
async fn private_addresses_are_out_of_reach() {
    let server = Server::start().await;
    let alice = server.user("alice").await;
    // Resolves to the loopback, which discovery must not touch.
    let ping = iq("get", "jmpp:ping", Some("localhost"), Value::Null);
    let answer = tokio::time::timeout(Duration::from_secs(5), alice.fails(ping)).await;
    assert_eq!(answer.unwrap(), 502);
}

#[tokio::test]
async fn federation_can_be_restricted() {
    let server = Server::with(|config| config.federation.deny = vec!["evil.test".into()]).await;
    let mut alice = server.user("alice").await;
    alice.say("eve@evil.test", "1", "hi").await;
    let error = alice.until(|s| s["type"] == "error").await;
    assert_eq!(error["data"]["reason"], "forbidden");
}
