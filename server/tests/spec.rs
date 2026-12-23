//! Keeps the specification honest: its examples must be stanzas, and a server must take them.

mod common;

use std::{fs, path::Path};

use common::*;
use jmppd::stanza::{Kind, Stanza};
use serde_json::{Value, json};

fn examples() -> Vec<(String, Value)> {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../spec");
    let mut files: Vec<_> = fs::read_dir(directory).unwrap().map(|e| e.unwrap().path()).collect();
    files.sort();
    let mut found = Vec::new();
    for file in files {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let text = fs::read_to_string(&file).unwrap();
        for (n, block) in text.split("```json\n").skip(1).enumerate() {
            let place = format!("{name}, example {}", n + 1);
            let json = block.split("```").next().unwrap();
            found.push((place, serde_json::from_str(json).expect("valid JSON")));
        }
    }
    found
}

#[test]
fn examples_are_stanzas() {
    let examples = examples();
    assert!(examples.len() > 25, "only {} examples found", examples.len());
    for (place, example) in examples {
        let stanza: Stanza =
            serde_json::from_value(example.clone()).unwrap_or_else(|e| panic!("{place}: {e}"));
        stanza.check_id().unwrap_or_else(|e| panic!("{place}: {}", e.text));
        // Nothing in an example is unknown to the implementation.
        assert_eq!(
            serde_json::to_value(&stanza).unwrap()["data"],
            example.get("data").cloned().unwrap_or(json!({})),
            "{place}"
        );
        for key in example.as_object().unwrap().keys() {
            assert!(serde_json::to_value(&stanza).unwrap().get(key).is_some(), "{place}: {key}");
        }
    }
}

#[tokio::test]
async fn a_server_takes_the_examples() {
    let server = Server::with(|config| {
        config.domain = "example.org".into();
        config.limits.stanzas_per_second = 1000.0;
    })
    .await;
    let mut alice = server.user("alice").await;
    let mut bob = server.user("bob").await;
    alice.befriend(&mut bob).await;
    alice.presence("bob@example.org", "unsubscribed").await;
    let me = json!("alice@example.org");

    for (place, example) in examples() {
        let stanza: Stanza = serde_json::from_value(example.clone()).unwrap();
        let request = stanza.source.is_none()
            && !matches!(stanza.kind, Kind::Service | Kind::Notification | Kind::Error)
            && example["data"]["type"] != "result";
        if !request {
            continue;
        }
        // What the examples take for granted.
        match example["struct"].as_str().unwrap() {
            "jmpp:bin:request#request" => {
                // Nobody has an avatar yet, which is an answer, too.
                assert_eq!(alice.fails(example).await, 404, "{place}");
                continue;
            }
            "jmpp:presence" if example["data"]["type"] == "subscribed" => {
                alice.presence("bob@example.org", "unsubscribed").await;
                bob.presence("alice@example.org", "subscribe").await;
            }
            "jmpp:room#role" => {
                bob.set("jmpp:room#join", Some("#talks@example.org"), Value::Null).await;
            }
            _ => {}
        }
        let (status, answer) = alice.send(example).await;
        assert_eq!(status, 200, "{place}: {answer}");
        assert!(answer["target"].is_null() || answer["target"] == me, "{place}: {answer}");
    }
}

/// Every link between the documents leads somewhere.
#[test]
fn links_are_alive() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let slug = |heading: &str| -> String {
        heading
            .trim_start_matches('#')
            .trim()
            .to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-'))
            .map(|c| if c == ' ' { '-' } else { c })
            .collect()
    };
    let mut documents: Vec<_> =
        fs::read_dir(root.join("spec")).unwrap().map(|e| e.unwrap().path()).collect();
    documents.extend(["README.md", "CONTRIBUTING.md"].map(|name| root.join(name)));
    for document in documents {
        let text = fs::read_to_string(&document).unwrap();
        for link in text.split("](").skip(1).filter_map(|rest| rest.split(')').next()) {
            if link.contains("://") {
                continue;
            }
            let (path, anchor) = link.split_once('#').unwrap_or((link, ""));
            let target = if path.is_empty() {
                document.clone()
            } else {
                document.parent().unwrap().join(path)
            };
            assert!(target.exists(), "{}: {link}", document.display());
            if !anchor.is_empty() {
                let text = fs::read_to_string(&target).unwrap();
                let found = text.lines().filter(|l| l.starts_with('#')).any(|l| slug(l) == anchor);
                assert!(found, "{}: {link}", document.display());
            }
        }
    }
}
