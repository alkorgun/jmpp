mod common;

use common::*;
use serde_json::{Value, json};

const ROOM: &str = "#talks@a.test";

async fn open_room(owner: &Client) {
    let config = json!({ "name": "Talks", "access": "open", "listed": true });
    let created = owner.set("jmpp:room#create", Some(ROOM), config).await;
    assert_eq!(created["role"], "owner");
}

async fn role(actor: &Client, whom: &str, role: &str) -> u16 {
    actor
        .send(iq("set", "jmpp:room#role", Some(ROOM), json!({ "this": whom, "role": role })))
        .await
        .0
}

#[tokio::test]
async fn members_talk() {
    let server = Server::start().await;
    let (mut alice, mut bob) = (server.user("alice").await, server.user("bob").await);
    open_room(&alice).await;
    alice.say(ROOM, "0", "anybody here?").await;
    assert_eq!(bob.fails(message(ROOM, "1", "hi")).await, 403);

    let listed = bob.get("jmpp:room#list", None, Value::Null).await;
    assert_eq!((&listed[0]["address"], &listed[0]["members"]), (&json!(ROOM), &json!(1)));
    bob.set("jmpp:room#join", Some(ROOM), json!({ "nick": "Bobby" })).await;
    assert_eq!(alice.notice("joined").await["data"]["who"], "bob@a.test");

    // Members see what was said before them.
    let page = bob.get("jmpp:archive", Some(ROOM), Value::Null).await;
    assert!(page["stanzas"].to_string().contains("anybody here?"));

    bob.say(ROOM, "1", "hi all").await;
    for member in [&mut alice, &mut bob] {
        let got = member.message("hi all").await;
        assert_eq!(got["source"], ROOM);
        assert_eq!(
            (&got["data"]["author"], &got["data"]["nick"]),
            (&json!("bob@a.test"), &json!("Bobby"))
        );
        assert_eq!(got["data"]["type"], "groupchat");
    }
    alice.ok(about(ROOM, "react", "1", json!(["👋"]))).await;
    bob.structure("jmpp:message#react").await;
    let page = bob.get("jmpp:archive", Some(ROOM), json!({ "limit": 1 })).await;
    assert_eq!(page["stanzas"][0]["state"]["reactions"], json!({ "👋": ["alice@a.test"] }));

    // Reading in a room stays private, but reaches one's other devices.
    alice.say(ROOM, "2", "welcome").await;
    bob.ok(about(ROOM, "read", "2", Value::Null)).await;
    bob.structure("jmpp:message#read").await;
    assert!(alice.drain().await.iter().all(|s| s["struct"] != "jmpp:message#read"));

    bob.set("jmpp:room#leave", Some(ROOM), Value::Null).await;
    alice.notice("left").await;
    assert_eq!(bob.get("jmpp:inbox", None, Value::Null).await, json!([]));
    assert_eq!(alice.fails(iq("set", "jmpp:room#leave", Some(ROOM), Value::Null)).await, 409);
}

#[tokio::test]
async fn moderation_respects_ranks() {
    let server = Server::start().await;
    let (alice, bob, mut carol) =
        (server.user("alice").await, server.user("bob").await, server.user("carol").await);
    open_room(&alice).await;
    for who in [&bob, &carol] {
        who.set("jmpp:room#join", Some(ROOM), Value::Null).await;
    }
    assert_eq!(role(&bob, "carol@a.test", "visitor").await, 403);
    assert_eq!(role(&alice, "bob@a.test", "admin").await, 200);
    assert_eq!(role(&bob, "alice@a.test", "none").await, 403);
    assert_eq!(role(&bob, "carol@a.test", "admin").await, 403);
    assert_eq!(role(&bob, "bob@a.test", "owner").await, 403);

    carol.say(ROOM, "rude", "something rude").await;
    alice.say(ROOM, "nice", "something nice").await;
    assert_eq!(carol.fails(about(ROOM, "retract", "nice", Value::Null)).await, 403);
    assert_eq!(bob.fails(about(ROOM, "retract", "nice", Value::Null)).await, 403);
    bob.ok(about(ROOM, "retract", "rude", Value::Null)).await;
    carol.structure("jmpp:message#retract").await;
    let own = carol.get("jmpp:archive", None, json!({ "with": ROOM })).await;
    assert!(!own.to_string().contains("something rude"));

    assert_eq!(role(&bob, "carol@a.test", "visitor").await, 200);
    assert_eq!(carol.fails(message(ROOM, "c", "let me speak")).await, 403);
    assert_eq!(role(&bob, "carol@a.test", "banned").await, 200);
    assert_eq!(carol.notice("banned").await["data"]["by"], "bob@a.test");
    assert_eq!(carol.fails(iq("set", "jmpp:room#join", Some(ROOM), Value::Null)).await, 403);
    let inbox = carol.get("jmpp:inbox", None, Value::Null).await;
    assert_eq!(inbox[0]["joined"], false);

    assert_eq!(role(&bob, "carol@a.test", "none").await, 200);
    carol.set("jmpp:room#join", Some(ROOM), Value::Null).await;
}

#[tokio::test]
async fn private_rooms_need_an_invitation() {
    let server = Server::start().await;
    let (alice, mut bob) = (server.user("alice").await, server.user("bob").await);
    alice.set("jmpp:room#create", Some(ROOM), json!({ "name": "Den" })).await;
    assert_eq!(bob.fails(iq("get", "jmpp:info", Some(ROOM), Value::Null)).await, 404);
    assert_eq!(bob.get("jmpp:room#list", None, Value::Null).await, json!([]));
    assert_eq!(bob.fails(iq("set", "jmpp:room#join", Some(ROOM), Value::Null)).await, 403);
    assert_eq!(bob.fails(iq("get", "jmpp:archive", Some(ROOM), Value::Null)).await, 403);
    assert_eq!(bob.fails(iq("get", "jmpp:room#members", Some(ROOM), Value::Null)).await, 403);

    alice
        .set("jmpp:room#invite", Some(ROOM), json!({ "this": "bob@a.test", "note": "come" }))
        .await;
    let invite = bob.structure("jmpp:notify:invite").await;
    assert_eq!(
        (&invite["data"]["author"], &invite["data"]["this"]),
        (&json!("alice@a.test"), &json!("come"))
    );
    let inbox = bob.get("jmpp:inbox", None, Value::Null).await;
    assert_eq!((&inbox[0]["joined"], &inbox[0]["unread"]), (&json!(false), &json!(1)));
    bob.set("jmpp:room#join", Some(ROOM), Value::Null).await;
    bob.ok(about(ROOM, "read", invite["id"].as_str().unwrap(), Value::Null)).await;
    assert_eq!(bob.get("jmpp:inbox", None, Value::Null).await[0]["unread"], 0);

    // Passing the room on is the way out for its owner.
    assert_eq!(role(&alice, "bob@a.test", "owner").await, 200);
    alice.set("jmpp:room#leave", Some(ROOM), Value::Null).await;
    bob.set("jmpp:room#config", Some(ROOM), json!({ "topic": "mine now" })).await;
    assert_eq!(bob.notice("config").await["data"]["this"]["topic"], "mine now");
    bob.set("jmpp:room#destroy", Some(ROOM), Value::Null).await;
    bob.notice("destroyed").await;
    assert_eq!(bob.fails(message(ROOM, "z", "echo?")).await, 404);
}
