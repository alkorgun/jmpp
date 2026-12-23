//! Agreements about binary data (JEP-020000). The bytes themselves travel over plain HTTP.

use std::sync::Arc;

use serde_json::{Value, json};

use super::Sender;
use crate::{
    address::Address,
    app::{App, SLOT_TTL_MS},
    auth,
    error::{Error, Result},
    stanza::{Kind, Stanza, format_time, now_ms},
    store::{accounts, files},
};

const MAX_AVATAR: u64 = 1024 * 1024;
pub const AVATAR_TYPES: &[&str] = &["image/png", "image/jpeg", "image/webp", "image/gif"];

pub async fn handle(app: &Arc<App>, sender: &Sender, stanza: Stanza) -> Result<Stanza> {
    let data = match stanza.schema.as_str() {
        "jmpp:bin:send#request" => offer(app, sender, &stanza).await?,
        "jmpp:bin:request#request" => locate(app, sender, &stanza).await?,
        schema => return Err(Error::unsupported(format!("unknown agreement: {schema}"))),
    };
    let schema = stanza.schema.replace("#request", "#answer");
    let mut answer = Stanza::new(Kind::Bin, &schema, data).with_id(&stanza.id);
    answer.source = Some(stanza.target.unwrap_or_else(|| app.config.server_address()));
    Ok(answer.to(&sender.address))
}

pub fn url(app: &App, id: &str, name: &str) -> String {
    // The name is a convenience for people; only the id counts.
    let safe: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' })
        .collect();
    format!("{}/files/{id}/{safe}", app.config.api())
}

/// "I would like to send this file": reserves a place and says where to put the bytes.
async fn offer(app: &Arc<App>, sender: &Sender, stanza: &Stanza) -> Result<Value> {
    sender.local()?;
    let purpose = stanza.require("type")?.to_owned();
    let size = stanza.data.get("size").and_then(Value::as_u64).filter(|size| *size > 0);
    let size = size.ok_or_else(|| Error::bad_request("data.size must be a positive integer"))?;
    let name = stanza.text("name", 255)?.unwrap_or("file");
    let name = name.rsplit(['/', '\\']).next().filter(|n| !n.is_empty()).unwrap_or("file");
    let name: String = name.chars().filter(|c| !c.is_control()).collect();
    let mime = stanza.text("mime", 127)?.unwrap_or("application/octet-stream").to_ascii_lowercase();
    if !is_mime(&mime) {
        return Err(Error::bad_request("data.mime is malformed"));
    }
    let max = match purpose.as_str() {
        "file" => app.config.limits.file_bytes,
        "avatar" if AVATAR_TYPES.contains(&mime.as_str()) => MAX_AVATAR,
        "avatar" => {
            return Err(Error::bad_request("an avatar must be a PNG, JPEG, WebP or GIF image"));
        }
        _ => return Err(Error::bad_request("data.type must be file or avatar")),
    };
    if size > max {
        return Err(Error::too_large(format!("the limit is {max} bytes")));
    }

    let (id, token) = (auth::new_token(), auth::new_token());
    let url = url(app, &id, &name);
    let file =
        files::File { id, owner: sender.address.clone(), purpose, name, mime, size, hash: None };
    let (quota, digest) = (app.config.limits.quota_bytes, auth::digest(&token));
    app.write(move |tx| {
        if files::usage(tx, &file.owner)?.saturating_add(file.size) > quota {
            return Err(Error::too_large("your storage quota is exhausted"));
        }
        files::create(tx, &file, &digest)
    })
    .await?;
    Ok(json!({
        "type": "accept",
        "url": url,
        "token": token,
        "size": size,
        "expires": format_time(now_ms() + SLOT_TTL_MS),
    }))
}

fn is_mime(raw: &str) -> bool {
    let token = |part: &str| {
        !part.is_empty()
            && part.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$&-^_.+".contains(&b))
    };
    raw.split_once('/').is_some_and(|(kind, sub)| token(kind) && token(sub))
}

/// "Where do I get this?": describes the avatar of an account or a file by its id.
async fn locate(app: &Arc<App>, sender: &Sender, stanza: &Stanza) -> Result<Value> {
    sender.local()?;
    let kind = stanza.require("type")?.to_owned();
    let this = stanza.require("this")?.to_owned();
    let site_api = app.config.api();
    let file = app
        .store
        .read(move |conn| {
            let url = match kind.as_str() {
                "avatar" => {
                    let who: Address = this.parse()?;
                    let profile = accounts::profile(conn, &who)?;
                    profile["avatar"].as_str().unwrap_or_default().to_owned()
                }
                "file" => this,
                _ => return Err(Error::bad_request("data.type must be file or avatar")),
            };
            let id =
                url.strip_prefix(&format!("{site_api}/files/")).and_then(|r| r.split('/').next());
            let file = match id {
                Some(id) => files::get(conn, id)?,
                None => None,
            };
            Ok(file.map(|(file, _, _)| file).filter(|file| file.hash.is_some()))
        })
        .await?
        .ok_or_else(|| Error::not_found("there is no such data on this server"))?;
    Ok(json!({
        "type": "accept",
        "url": url(app, &file.id, &file.name),
        "name": file.name,
        "mime": file.mime,
        "size": file.size,
        "hash": file.hash,
    }))
}
