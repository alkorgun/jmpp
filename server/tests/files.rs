mod common;

use common::*;
use serde_json::{Value, json};

async fn offer(client: &Client, data: Value) -> (u16, Value) {
    let request = json!({
        "id": unique(), "type": "bin", "struct": "jmpp:bin:send#request", "data": data,
    });
    client.send(request).await
}

async fn put(client: &Client, slot: &Value, body: &'static [u8]) -> u16 {
    let request = client.http.put(slot["url"].as_str().unwrap());
    let request = request.bearer_auth(slot["token"].as_str().unwrap()).body(body);
    request.send().await.unwrap().status().as_u16()
}

async fn upload(client: &Client, kind: &str, mime: &str, body: &'static [u8]) -> String {
    let data = json!({ "type": kind, "name": "a/b/ph öto.png", "mime": mime, "size": body.len() });
    let (status, answer) = offer(client, data).await;
    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["struct"], "jmpp:bin:send#answer");
    assert_eq!(put(client, &answer["data"], body).await, 201);
    answer["data"]["url"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn files_travel_by_url() {
    let server = Server::start().await;
    let (alice, bob) = (server.user("alice").await, server.user("bob").await);
    let url = upload(&alice, "file", "text/html", b"<script>alert(1)</script>").await;
    assert!(url.ends_with("/ph__to.png"), "{url}");

    let response = bob.http.get(&url).header("range", "bytes=1-6").send().await.unwrap();
    assert_eq!(response.status(), 206);
    // Whatever it is, it does not run in a browser.
    assert_eq!(response.headers()["content-disposition"], "attachment");
    assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    assert_eq!(response.headers()["content-security-policy"], "default-src 'none'; sandbox");
    assert_eq!(&response.bytes().await.unwrap()[..], b"script");

    let file = json!({ "url": url, "name": "x.html", "mime": "text/html", "size": 25 });
    let mut stanza = message("bob@a.test", "1", "look");
    stanza["data"]["files"] = json!([file]);
    alice.ok(stanza).await;
    let locate = json!({
        "id": "l", "type": "bin", "struct": "jmpp:bin:request#request",
        "data": { "type": "file", "this": url },
    });
    let hash = bob.ok(locate).await["data"]["hash"].as_str().unwrap().to_owned();
    assert!(hash.starts_with("sha-256:"));

    // Taking the message back takes the file back.
    alice.ok(about("bob@a.test", "retract", "1", Value::Null)).await;
    assert_eq!(bob.http.get(&url).send().await.unwrap().status(), 404);
}

#[tokio::test]
async fn slots_are_strict() {
    let server = Server::with(|config| {
        config.limits.file_bytes = 100;
        config.limits.quota_bytes = 120;
    })
    .await;
    let alice = server.user("alice").await;
    let (status, _) = offer(&alice, json!({ "type": "file", "size": 101 })).await;
    assert_eq!(status, 413);
    let (_, answer) = offer(&alice, json!({ "type": "file", "size": 5 })).await;
    let slot = &answer["data"];
    assert_eq!(put(&alice, slot, b"1234").await, 400);
    assert_eq!(put(&alice, slot, b"123456").await, 400);
    let mut stolen = slot.clone();
    stolen["token"] = json!("guess");
    assert_eq!(put(&alice, &stolen, b"12345").await, 401);
    assert_eq!(alice.http.get(slot["url"].as_str().unwrap()).send().await.unwrap().status(), 404);
    assert_eq!(put(&alice, slot, b"12345").await, 201);
    assert_eq!(put(&alice, slot, b"54321").await, 409);
    offer(&alice, json!({ "type": "file", "size": 100 })).await;
    let (status, _) = offer(&alice, json!({ "type": "file", "size": 100 })).await;
    assert_eq!(status, 413, "quota");
}

#[tokio::test]
async fn avatars_are_images_of_ones_own() {
    let server = Server::start().await;
    let (alice, bob) = (server.user("alice").await, server.user("bob").await);
    let svg = json!({ "type": "avatar", "mime": "image/svg+xml", "size": 5 });
    assert_eq!(offer(&alice, svg).await.0, 400);
    let first = upload(&alice, "avatar", "image/png", b"first").await;
    let set = |url: &str| iq("set", "jmpp:profile", None, json!({ "avatar": url }));
    assert_eq!(alice.fails(set("https://tracker.example/pixel.png")).await, 400);
    assert_eq!(bob.fails(set(&first)).await, 400);
    alice.ok(set(&first)).await;
    let locate = json!({
        "id": "l", "type": "bin", "struct": "jmpp:bin:request#request",
        "data": { "type": "avatar", "this": "alice@a.test" },
    });
    assert_eq!(bob.ok(locate).await["data"]["url"], first);

    let second = upload(&alice, "avatar", "image/png", b"second").await;
    alice.ok(set(&second)).await;
    assert_eq!(bob.http.get(&first).send().await.unwrap().status(), 404);
}
