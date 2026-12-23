//! Real servers on real sockets, and a small client.
#![allow(dead_code)]

use std::{sync::Arc, time::Duration};

use futures_util::StreamExt;
use jmppd::{
    app::App,
    config::{Config, Registration},
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::{net::TcpListener, sync::mpsc, task::JoinHandle};

pub const PASSWORD: &str = "correct horse battery";

pub struct Server {
    pub app: Arc<App>,
    pub url: String,
    pub domain: String,
    task: JoinHandle<()>,
    _data: Option<TempDir>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Server {
    pub async fn start() -> Self {
        Self::with(|_| {}).await
    }

    pub async fn with(adjust: impl FnOnce(&mut Config)) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let data = TempDir::new().unwrap();
        let mut config = config("a.test", &listener);
        config.data_dir = data.path().to_owned();
        adjust(&mut config);
        Self::run(listener, config, Some(data)).await
    }

    async fn run(listener: TcpListener, config: Config, data: Option<TempDir>) -> Self {
        let config = config.finish().unwrap();
        let (url, domain) = (config.public_url.clone(), config.domain.clone());
        let app = App::new(config).await.unwrap();
        let serving = jmppd::serve(app.clone(), listener, std::future::pending());
        let task = tokio::spawn(async move { serving.await.unwrap() });
        Self { app, url, domain, task, _data: data }
    }

    /// Creates an account, logs in and opens a stream.
    pub async fn user(&self, name: &str) -> Client {
        let (status, body) = self
            .post("/accounts", json!({ "user": name, "password": PASSWORD, "resource": "test" }))
            .await;
        assert_eq!(status, 201, "{body}");
        self.client(&body).await
    }

    pub async fn login(&self, name: &str) -> Client {
        let (status, body) =
            self.post("/sessions", json!({ "user": name, "password": PASSWORD })).await;
        assert_eq!(status, 201, "{body}");
        self.client(&body).await
    }

    async fn client(&self, body: &Value) -> Client {
        let mut client = Client {
            http: reqwest::Client::new(),
            api: format!("{}/jmpp/v1", self.url),
            token: body["token"].as_str().unwrap().to_owned(),
            session: body["session"].as_str().unwrap().to_owned(),
            address: body["address"].as_str().unwrap().to_owned(),
            events: None,
            seen: Vec::new(),
        };
        client.connect(None).await;
        client
    }

    pub async fn post(&self, path: &str, body: Value) -> (u16, Value) {
        let request = reqwest::Client::new().post(format!("{}/jmpp/v1{path}", self.url));
        let response = request.body(body.to_string()).send().await.unwrap();
        let status = response.status().as_u16();
        (status, serde_json::from_slice(&response.bytes().await.unwrap()).unwrap())
    }
}

fn config(domain: &str, listener: &TcpListener) -> Config {
    let mut config = Config {
        domain: domain.into(),
        public_url: format!("http://{}", listener.local_addr().unwrap()),
        registration: Registration::Open,
        ..Config::default()
    };
    config.limits.presence_grace_seconds = 0;
    config.limits.logins_per_minute = 1000.0;
    config
}

/// Two servers that know where to find each other.
pub async fn pair() -> (Server, Server) {
    let (a, b) = (
        TcpListener::bind("127.0.0.1:0").await.unwrap(),
        TcpListener::bind("127.0.0.1:0").await.unwrap(),
    );
    let (mut left, mut right) = (config("a.test", &a), config("b.test", &b));
    left.federation.peers.insert("b.test".into(), right.public_url.clone());
    right.federation.peers.insert("a.test".into(), left.public_url.clone());
    let (dir_a, dir_b) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    left.data_dir = dir_a.path().to_owned();
    right.data_dir = dir_b.path().to_owned();
    (Server::run(a, left, Some(dir_a)).await, Server::run(b, right, Some(dir_b)).await)
}

pub struct Client {
    pub http: reqwest::Client,
    pub api: String,
    pub token: String,
    pub session: String,
    pub address: String,
    events: Option<(mpsc::UnboundedReceiver<Value>, JoinHandle<()>)>,
    seen: Vec<Value>,
}

impl Client {
    /// Opens a stream and waits for the greeting.
    pub async fn connect(&mut self, after: Option<u64>) -> Value {
        self.disconnect();
        let mut request = self.http.get(format!("{}/stream", self.api)).bearer_auth(&self.token);
        if let Some(after) = after {
            request = request.header("last-event-id", after.to_string());
        }
        let response = request.send().await.unwrap();
        assert_eq!(response.status(), 200);
        let (sender, receiver) = mpsc::unbounded_channel();
        let task = tokio::spawn(async move {
            let (mut chunks, mut buffer) = (response.bytes_stream(), Vec::new());
            while let Some(Ok(chunk)) = chunks.next().await {
                buffer.extend_from_slice(&chunk);
                while let Some(end) = buffer.iter().position(|byte| *byte == b'\n') {
                    let line: Vec<u8> = buffer.drain(..=end).collect();
                    if let Some(data) = line.strip_prefix(b"data: ") {
                        let _ = sender.send(serde_json::from_slice(data).unwrap());
                    }
                }
            }
        });
        self.events = Some((receiver, task));
        self.until(|s| s["struct"] == "jmpp:service#ready").await
    }

    pub fn disconnect(&mut self) {
        if let Some((_, task)) = self.events.take() {
            task.abort();
        }
        self.seen.clear();
    }

    /// The next stanza on the stream that matches; the others are kept for later.
    pub async fn until(&mut self, matches: impl Fn(&Value) -> bool) -> Value {
        if let Some(at) = self.seen.iter().position(&matches) {
            return self.seen.remove(at);
        }
        let (events, _) = self.events.as_mut().expect("not connected");
        loop {
            let next = tokio::time::timeout(Duration::from_secs(10), events.recv()).await;
            let Ok(Some(stanza)) = next else {
                panic!("{} has not got it; seen: {:#?}", self.address, self.seen);
            };
            if matches(&stanza) {
                return stanza;
            }
            self.seen.push(stanza);
        }
    }

    pub async fn message(&mut self, text: &str) -> Value {
        self.until(|s| s["struct"] == "jmpp:message" && s["data"]["this"] == text).await
    }

    pub async fn structure(&mut self, name: &str) -> Value {
        self.until(|s| s["struct"] == name).await
    }

    pub async fn notice(&mut self, kind: &str) -> Value {
        self.until(|s| s["struct"] == "jmpp:notify:room" && s["data"]["type"] == kind).await
    }

    /// Everything that has arrived, after giving stragglers a moment.
    pub async fn drain(&mut self) -> Vec<Value> {
        tokio::time::sleep(Duration::from_millis(200)).await;
        let (events, _) = self.events.as_mut().expect("not connected");
        while let Ok(stanza) = events.try_recv() {
            self.seen.push(stanza);
        }
        std::mem::take(&mut self.seen)
    }

    pub async fn send(&self, stanza: Value) -> (u16, Value) {
        let request = self.http.post(format!("{}/stanzas", self.api)).bearer_auth(&self.token);
        let response = request.body(stanza.to_string()).send().await.unwrap();
        let status = response.status().as_u16();
        (status, serde_json::from_slice(&response.bytes().await.unwrap()).unwrap())
    }

    pub async fn ok(&self, stanza: Value) -> Value {
        let (status, answer) = self.send(stanza.clone()).await;
        assert_eq!(status, 200, "{stanza}\n{answer}");
        answer
    }

    /// Sends what must fail and returns the code.
    pub async fn fails(&self, stanza: Value) -> u16 {
        let (status, answer) = self.send(stanza).await;
        assert_eq!(answer["type"], "error", "{answer}");
        assert_eq!(answer["data"]["code"], status);
        status
    }

    pub async fn say(&self, target: &str, id: &str, text: &str) -> Value {
        self.ok(message(target, id, text)).await
    }

    pub async fn get(&self, name: &str, target: Option<&str>, data: Value) -> Value {
        self.ok(iq("get", name, target, data)).await["data"]["this"].take()
    }

    pub async fn set(&self, name: &str, target: Option<&str>, data: Value) -> Value {
        self.ok(iq("set", name, target, data)).await["data"]["this"].take()
    }

    pub async fn presence(&self, target: &str, kind: &str) {
        self.ok(json!({
            "id": unique(), "type": "presence", "struct": "jmpp:presence",
            "target": target, "data": { "type": kind },
        }))
        .await;
    }

    /// Makes two clients contacts of each other.
    pub async fn befriend(&mut self, other: &mut Client) {
        self.presence(&other.address, "subscribe").await;
        other.until(|s| s["data"]["state"] == "incoming").await;
        other.presence(&self.address, "subscribed").await;
        self.until(|s| s["data"]["state"] == "mutual").await;
    }

    pub async fn poll(&self, after: Option<u64>, wait: u64) -> Value {
        let after = after.map(|after| format!("&after={after}")).unwrap_or_default();
        let request = self
            .http
            .get(format!("{}/stream?wait={wait}{after}", self.api))
            .header("accept", "application/json")
            .bearer_auth(&self.token);
        serde_json::from_slice(&request.send().await.unwrap().bytes().await.unwrap()).unwrap()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.disconnect();
    }
}

pub fn unique() -> String {
    jmppd::stanza::new_id()
}

pub fn message(target: &str, id: &str, text: &str) -> Value {
    json!({
        "id": id, "type": "message", "struct": "jmpp:message",
        "target": target, "data": { "this": text },
    })
}

/// A message that refers to another one.
pub fn about(target: &str, what: &str, reference: &str, this: Value) -> Value {
    json!({
        "id": unique(), "type": "message", "struct": format!("jmpp:message#{what}"),
        "target": target, "data": { "ref": reference, "this": this },
    })
}

pub fn iq(kind: &str, name: &str, target: Option<&str>, mut data: Value) -> Value {
    if data.is_null() {
        data = json!({});
    }
    data["type"] = kind.into();
    let mut stanza = json!({ "id": unique(), "type": "iq", "struct": name, "data": data });
    if let Some(target) = target {
        stanza["target"] = target.into();
    }
    stanza
}
