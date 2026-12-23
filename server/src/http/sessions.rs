//! Registration, login and logout: what happens before there is an address to speak from.

use std::sync::Arc;

use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};

use super::{Authorized, Body, Peer, client_ip};
use crate::{
    address::Address,
    app::App,
    auth,
    config::Registration,
    error::{Error, Result},
    stanza::new_id,
    store::{accounts, accounts::Session},
};

#[derive(Deserialize)]
pub struct Credentials {
    /// `alice` or `alice@example.org`.
    user: String,
    password: String,
    /// What the device calls itself.
    #[serde(default)]
    resource: Option<String>,
}

#[derive(Serialize)]
struct Opened {
    address: Address,
    session: String,
    token: String,
}

fn account(app: &App, user: &str) -> Result<Address> {
    let domain = &app.config.domain;
    let address = match user.split_once('@') {
        None => Address::user(user, domain)?,
        Some(_) => user.parse()?,
    };
    if !address.is_user() || !app.config.is_local(&address) {
        return Err(Error::bad_request(format!("this server is home to {domain} only")));
    }
    Ok(address)
}

pub async fn register(
    State(app): State<Arc<App>>,
    peer: Peer,
    headers: HeaderMap,
    Body(credentials): Body<Credentials>,
) -> Result<Response> {
    if app.config.registration != Registration::Open {
        return Err(Error::forbidden("registration is closed"));
    }
    app.logins.check(&client_ip(&app, peer.0, &headers))?;
    let address = account(&app, &credentials.user)?;
    auth::check_password(&credentials.password)?;
    let hash = app.hash_password(credentials.password.clone()).await?;
    let new = address.clone();
    app.write(move |tx| accounts::create(tx, &new, &hash)).await?;
    let opened = open(&app, address, credentials.resource).await?;
    Ok((StatusCode::CREATED, Json(opened)).into_response())
}

pub async fn login(
    State(app): State<Arc<App>>,
    peer: Peer,
    headers: HeaderMap,
    Body(credentials): Body<Credentials>,
) -> Result<Response> {
    let ip = client_ip(&app, peer.0, &headers);
    app.logins.check(&ip)?;
    let address = account(&app, &credentials.user)?;
    // Per pair, so that nobody can lock others out by guessing.
    app.logins.check(&format!("{ip} {address}"))?;
    let who = address.clone();
    let hash = app.store.read(move |conn| accounts::password(conn, &who)).await?;
    if !app.verify_password(credentials.password, hash).await? {
        return Err(Error::unauthorized("wrong user name or password"));
    }
    let opened = open(&app, address, credentials.resource).await?;
    Ok((StatusCode::CREATED, Json(opened)).into_response())
}

async fn open(app: &Arc<App>, address: Address, resource: Option<String>) -> Result<Opened> {
    let resource: String =
        resource.unwrap_or_default().chars().filter(|c| !c.is_control()).take(64).collect();
    let resource = if resource.trim().is_empty() { "unnamed".to_owned() } else { resource };
    let token = auth::new_token();
    let session = Session { id: new_id(), account: address.clone() };
    let (hash, id) = (auth::digest(&token), session.id.clone());
    app.write(move |tx| accounts::open_session(tx, &session, &hash, &resource)).await?;
    Ok(Opened { address, session: id, token })
}

pub async fn logout(State(app): State<Arc<App>>, session: Authorized) -> Result<StatusCode> {
    let Session { id, account } = session.0;
    let (who, victim) = (account.clone(), id.clone());
    app.write(move |tx| accounts::close_session(tx, &who, &victim)).await?;
    app.hub.close(&account, &id);
    Ok(StatusCode::NO_CONTENT)
}
