mod common;

use common::*;
use serde_json::{Value, json};

#[tokio::test]
async fn delivers_to_every_device() {
    let server = Server::start().await;
    let (mut alice, mut bob) = (server.user("alice").await, server.user("bob").await);
    let mut laptop = server.login("bob@a.test").await;

    let ack = alice.say("bob@a.test", "St#01", "Hello from the hell!").await;
    assert_eq!((&ack["struct"], &ack["id"]), (&json!("jmpp:service#ack"), &json!("St#01")));

    for device in [&mut bob, &mut laptop, &mut alice] {
        let got = device.message("Hello from the hell!").await;
        assert_eq!(got["source"], "alice@a.test");
        assert_eq!(got["data"]["type"], "chat");
        assert_eq!(got["time"], ack["time"]);
    }
}

#[tokio::test]
async fn resending_changes_nothing() {
    let server = Server::start().await;
    let (alice, mut bob) = (server.user("alice").await, server.user("bob").await);
    let first = alice.say("bob@a.test", "x", "once").await;
    let second = alice.say("bob@a.test", "x", "once").await;
    assert_eq!((&first["seq"], &first["time"]), (&second["seq"], &second["time"]));
    bob.message("once").await;
    assert!(bob.drain().await.iter().all(|s| s["struct"] != "jmpp:message"));
    // An id is unique within the conversation, whoever writes.
    assert_eq!(bob.fails(message("alice@a.test", "x", "mine")).await, 409);
}

#[tokio::test]
async fn resumes_without_gaps() {
    let server = Server::with(|config| config.limits.stanzas_per_second = 1000.0).await;
    let (alice, mut bob) = (server.user("alice").await, server.user("bob").await);
    alice.say("bob@a.test", "0", "m0").await;
    let seen = bob.message("m0").await["seq"].as_u64().unwrap();
    bob.disconnect();
    // More than the server reads from the log at once.
    for n in 1..=450 {
        alice.say("bob@a.test", &n.to_string(), &format!("m{n}")).await;
    }
    let ready = bob.connect(Some(seen)).await;
    assert_eq!(ready["data"]["resumed"], true);
    let mut last = seen;
    for n in 1..=450 {
        let seq = bob.message(&format!("m{n}")).await["seq"].as_u64().unwrap();
        assert!(seq > last);
        last = seq;
    }
    // A position from the future means that the client knows another log.
    assert_eq!(bob.connect(Some(last + 1000)).await["data"]["resumed"], false);
}

#[tokio::test]
async fn long_polling_works_too() {
    let server = Server::start().await;
    let (alice, bob) = (server.user("alice").await, server.user("bob").await);
    let start = bob.poll(None, 0).await["seq"].as_u64().unwrap();
    let (polled, _) = tokio::join!(bob.poll(Some(start), 10), async {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        alice.say("bob@a.test", "1", "ping").await
    });
    let stanzas = polled["stanzas"].as_array().unwrap();
    assert!(stanzas.iter().any(|s| s["data"]["this"] == "ping"), "{polled}");
    assert!(polled["seq"].as_u64().unwrap() > start);
}

#[tokio::test]
async fn edits_reactions_and_retractions_end_up_in_history() {
    let server = Server::start().await;
    let (alice, mut bob) = (server.user("alice").await, server.user("bob").await);
    alice.say("bob@a.test", "m1", "helo").await;
    alice.say("bob@a.test", "m2", "secret").await;
    alice.ok(about("bob@a.test", "edit", "m1", json!("hello"))).await;
    bob.ok(about("alice@a.test", "react", "m1", json!(["👍", "🔥"]))).await;
    bob.ok(about("alice@a.test", "react", "m1", json!(["👍"]))).await;
    alice.ok(about("bob@a.test", "retract", "m2", Value::Null)).await;
    bob.structure("jmpp:message#retract").await;

    assert_eq!(bob.fails(about("alice@a.test", "edit", "m1", json!("hacked"))).await, 403);
    assert_eq!(bob.fails(about("alice@a.test", "retract", "m1", Value::Null)).await, 403);
    assert_eq!(bob.fails(about("alice@a.test", "react", "m2", json!(["👍"]))).await, 410);
    assert_eq!(bob.fails(about("alice@a.test", "react", "nope", json!(["👍"]))).await, 404);

    for (reader, with) in [(&alice, "bob@a.test"), (&bob, "alice@a.test")] {
        let page = reader.get("jmpp:archive", None, json!({ "with": with })).await;
        let stanzas = page["stanzas"].as_array().unwrap();
        assert_eq!(stanzas.len(), 2);
        assert_eq!(stanzas[0]["data"]["this"], "hello");
        assert_eq!(stanzas[0]["state"]["reactions"], json!({ "👍": ["bob@a.test"] }));
        assert!(stanzas[0]["state"]["edited"].is_string());
        assert!(stanzas[1]["state"]["retracted"].is_string());
        assert!(!stanzas[1].to_string().contains("secret"));
    }
    // Neither does a client that has been away see what was taken back.
    bob.connect(Some(0)).await;
    assert!(!json!(bob.drain().await).to_string().contains("secret"));
}

#[tokio::test]
async fn history_is_paged() {
    let server = Server::start().await;
    let (alice, bob) = (server.user("alice").await, server.user("bob").await);
    for n in 0..7 {
        alice.say("bob@a.test", &format!("m{n}"), &n.to_string()).await;
    }
    let page = async |before: Option<&str>| {
        let data = json!({ "with": "alice@a.test", "limit": 3, "before": before });
        let page = bob.get("jmpp:archive", None, data).await;
        let ids: Vec<String> = page["stanzas"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["id"].as_str().unwrap().to_owned())
            .collect();
        (ids.join(" "), page["more"].as_bool().unwrap())
    };
    assert_eq!(page(None).await, ("m4 m5 m6".into(), true));
    assert_eq!(page(Some("m4")).await, ("m1 m2 m3".into(), true));
    assert_eq!(page(Some("m1")).await, ("m0".into(), false));
}

#[tokio::test]
async fn counts_unread_and_tells_what_was_read() {
    let server = Server::start().await;
    let (mut alice, mut bob) = (server.user("alice").await, server.user("bob").await);
    for id in ["1", "2", "3"] {
        alice.say("bob@a.test", id, id).await;
    }
    let unread =
        async |who: &Client| who.get("jmpp:inbox", None, Value::Null).await[0]["unread"].clone();
    assert_eq!((unread(&alice).await, unread(&bob).await), (json!(0), json!(3)));

    bob.ok(about("alice@a.test", "read", "2", Value::Null)).await;
    assert_eq!(unread(&bob).await, 1);
    assert_eq!(alice.structure("jmpp:message#read").await["data"]["ref"], "2");
    let inbox = alice.get("jmpp:inbox", None, Value::Null).await;
    assert_eq!(inbox[0]["peer_read"], "2");
    assert_eq!(inbox[0]["last"]["data"]["this"], "3");

    // Reading does not go backwards, and answering means having read.
    bob.ok(about("alice@a.test", "read", "1", Value::Null)).await;
    assert_eq!(unread(&bob).await, 1);
    bob.say("alice@a.test", "4", "answer").await;
    assert_eq!(unread(&bob).await, 0);
    bob.drain().await;
}

#[tokio::test]
async fn contacts_agree_and_see_each_other() {
    let server = Server::start().await;
    let (mut alice, mut bob) = (server.user("alice").await, server.user("bob").await);
    alice.befriend(&mut bob).await;
    alice.until(|s| s["type"] == "presence" && s["source"] == "bob@a.test").await;

    let dnd = json!({ "type": "available", "show": "dnd", "this": "coding" });
    bob.ok(json!({ "id": "p", "type": "presence", "struct": "jmpp:presence", "data": dnd })).await;
    let seen = alice.until(|s| s["data"]["show"] == "dnd").await;
    assert_eq!(seen["data"]["this"], "coding");

    bob.disconnect();
    let gone = alice.until(|s| s["data"]["type"] == "unavailable").await;
    assert_eq!(gone["source"], "bob@a.test");

    alice.set("jmpp:roster", None, json!({ "contact": "bob@a.test", "name": "Bobby" })).await;
    let roster = alice.get("jmpp:roster", None, Value::Null).await;
    assert_eq!((&roster[0]["state"], &roster[0]["name"]), (&json!("mutual"), &json!("Bobby")));

    bob.presence("alice@a.test", "unsubscribed").await;
    alice.until(|s| s["struct"] == "jmpp:notify:roster" && s["data"]["state"].is_null()).await;
    assert_eq!(alice.get("jmpp:roster", None, Value::Null).await, json!([]));
}

#[tokio::test]
async fn blocking_works() {
    let server = Server::start().await;
    let (alice, mut bob) = (server.user("alice").await, server.user("bob").await);
    bob.set("jmpp:block#add", None, json!({ "this": "alice@a.test" })).await;
    assert_eq!(alice.fails(message("bob@a.test", "1", "hi")).await, 403);
    assert_eq!(bob.fails(message("alice@a.test", "2", "hi")).await, 403);
    // A request for contact vanishes without a trace.
    alice.presence("bob@a.test", "subscribe").await;
    assert!(bob.drain().await.iter().all(|s| s["type"] != "notification"));
    bob.set("jmpp:block#remove", None, json!({ "this": "alice@a.test" })).await;
    alice.say("bob@a.test", "1", "hi").await;
}

#[tokio::test]
async fn typing_is_not_stored() {
    let server = Server::start().await;
    let (alice, mut bob) = (server.user("alice").await, server.user("bob").await);
    let typing = json!({
        "id": "t", "type": "message", "struct": "jmpp:message#typing",
        "target": "bob@a.test", "data": { "this": "composing" },
    });
    alice.ok(typing).await;
    let got = bob.structure("jmpp:message#typing").await;
    assert_eq!((&got["source"], &got["seq"]), (&json!("alice@a.test"), &Value::Null));
    assert_eq!(bob.get("jmpp:inbox", None, Value::Null).await, json!([]));
}

#[tokio::test]
async fn sessions_can_be_closed() {
    let server = Server::start().await;
    let alice = server.user("alice").await;
    let mut lost = server.login("alice").await;
    assert_eq!(alice.get("jmpp:session", None, Value::Null).await.as_array().unwrap().len(), 2);
    alice.set("jmpp:session#close", None, json!({ "this": lost.session })).await;
    assert_eq!(lost.fails(iq("get", "jmpp:ping", None, Value::Null)).await, 401);
    lost.disconnect();

    let lost = server.login("alice").await;
    let change = json!({ "old": PASSWORD, "new": "another long password" });
    alice.set("jmpp:account#password", None, change).await;
    assert_eq!(lost.fails(iq("get", "jmpp:ping", None, Value::Null)).await, 401);
    let (status, _) =
        server.post("/sessions", json!({ "user": "alice", "password": PASSWORD })).await;
    assert_eq!(status, 401);
}

#[tokio::test]
async fn refuses_nonsense() {
    let server = Server::start().await;
    let alice = server.user("alice").await;
    server.user("bob").await;
    let with = |key: &str, value: Value| {
        let mut stanza = message("bob@a.test", &unique(), "hi");
        stanza[key] = value;
        stanza
    };
    assert_eq!(alice.fails(message("nobody@a.test", "1", "hi")).await, 404);
    assert_eq!(alice.fails(message("bob@a.test", "1", "  ")).await, 400);
    assert_eq!(alice.fails(with("id", json!("with space"))).await, 400);
    assert_eq!(alice.fails(with("struct", json!("jmpp:message#nope"))).await, 501);
    assert_eq!(alice.fails(with("type", json!("service"))).await, 400);
    assert_eq!(alice.fails(with("target", json!("a@b@c"))).await, 400);
    assert_eq!(alice.fails(with("data", json!({ "this": "x".repeat(70_000) }))).await, 413);
    assert_eq!(alice.fails(with("data", json!({ "this": "x", "files": [{}] }))).await, 400);
    let script = json!([{ "url": "javascript:alert(1)", "name": "x", "mime": "a/b", "size": 1 }]);
    assert_eq!(alice.fails(with("data", json!({ "files": script }))).await, 400);

    // What only servers may write is dropped, what is unknown is kept.
    let mut forged = message("bob@a.test", "f", "hi");
    forged["source"] = json!("bob@a.test");
    forged["state"] = json!({ "edited": "never" });
    forged["data"]["author"] = json!("bob@a.test");
    forged["data"]["x-color"] = json!("green");
    alice.ok(forged).await;
    let page = alice.get("jmpp:archive", None, json!({ "with": "bob@a.test" })).await;
    let stored = &page["stanzas"][0];
    assert_eq!((&stored["source"], &stored["state"]), (&json!("alice@a.test"), &Value::Null));
    assert_eq!(
        (&stored["data"]["author"], &stored["data"]["x-color"]),
        (&Value::Null, &json!("green"))
    );
}

#[tokio::test]
async fn limits_the_rate() {
    let server = Server::with(|config| config.limits.stanzas_per_second = 0.5).await;
    let alice = server.user("alice").await;
    // The stream has taken one of five already.
    let mut codes = Vec::new();
    for _ in 0..6 {
        codes.push(alice.send(iq("get", "jmpp:ping", None, Value::Null)).await.0);
    }
    assert_eq!(codes, [200, 200, 200, 200, 429, 429]);
}

#[tokio::test]
async fn registration_may_be_closed() {
    let server = Server::with(|config| config.registration = Default::default()).await;
    let (status, answer) =
        server.post("/accounts", json!({ "user": "alice", "password": PASSWORD })).await;
    assert_eq!((status, &answer["data"]["reason"]), (403, &json!("forbidden")));
}
