//! Signed requests between servers: a fixed profile of HTTP Message Signatures (RFC 9421).

use axum::http::HeaderMap;
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};

pub const ORIGIN: &str = "jmpp-origin";
pub const DESTINATION: &str = "jmpp-destination";
const COMPONENTS: &str = r#"("@method" "@path" "content-digest" "jmpp-origin" "jmpp-destination")"#;
/// How far the clocks of two servers may be apart, in seconds.
pub const MAX_SKEW: i64 = 300;

pub fn content_digest(body: &[u8]) -> String {
    format!("sha-256=:{}:", BASE64.encode(Sha256::digest(body)))
}

fn base(path: &str, digest: &str, origin: &str, destination: &str, params: &str) -> String {
    format!(
        "\"@method\": POST\n\"@path\": {path}\n\"content-digest\": {digest}\n\
         \"jmpp-origin\": {origin}\n\"jmpp-destination\": {destination}\n\
         \"@signature-params\": {params}"
    )
}

/// Returns the headers of a signed POST request.
pub fn sign(
    key: &SigningKey,
    key_id: &str,
    path: &str,
    origin: &str,
    destination: &str,
    body: &[u8],
    now: i64,
) -> [(&'static str, String); 5] {
    let nonce = crate::auth::new_token();
    let params =
        format!("{COMPONENTS};created={now};nonce=\"{nonce}\";keyid=\"{key_id}\";alg=\"ed25519\"");
    let digest = content_digest(body);
    let signature = key.sign(base(path, &digest, origin, destination, &params).as_bytes());
    [
        ("content-digest", digest),
        (ORIGIN, origin.to_owned()),
        (DESTINATION, destination.to_owned()),
        ("signature-input", format!("jmpp={params}")),
        ("signature", format!("jmpp=:{}:", BASE64.encode(signature.to_bytes()))),
    ]
}

/// A request whose shape is fine, but whose signature is yet to be checked.
#[derive(Debug)]
pub struct Claim {
    pub origin: String,
    pub key_id: String,
    pub nonce: String,
    signature: Signature,
    base: String,
}

impl Claim {
    pub fn read(
        headers: &HeaderMap,
        path: &str,
        destination: &str,
        body: &[u8],
        now: i64,
    ) -> Result<Self> {
        let header = |name: &str| {
            headers
                .get(name)
                .and_then(|value| value.to_str().ok())
                .ok_or_else(|| Error::unauthorized(format!("the {name} header is missing")))
        };
        let origin = header(ORIGIN)?;
        if header(DESTINATION)? != destination {
            return Err(Error::unauthorized("the request is meant for another server"));
        }
        let digest = header("content-digest")?;
        if digest != content_digest(body) {
            return Err(Error::unauthorized("content-digest does not match the body"));
        }
        let malformed = || Error::unauthorized("malformed signature");
        let params = header("signature-input")?.strip_prefix("jmpp=").ok_or_else(malformed)?;
        let rest = params.strip_prefix(COMPONENTS).ok_or_else(malformed)?;
        let param = |name: &str| {
            rest.split(';')
                .find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='))
                .map(|value| value.trim_matches('"'))
                .ok_or_else(malformed)
        };
        let created: i64 = param("created")?.parse().map_err(|_| malformed())?;
        if (now - created).abs() > MAX_SKEW {
            return Err(Error::unauthorized("the signature is too old or from the future"));
        }
        let signature = header("signature")?
            .strip_prefix("jmpp=:")
            .and_then(|value| value.strip_suffix(':'))
            .and_then(|value| BASE64.decode(value).ok())
            .and_then(|bytes| Signature::from_slice(&bytes).ok())
            .ok_or_else(malformed)?;
        Ok(Self {
            origin: origin.to_owned(),
            key_id: param("keyid")?.to_owned(),
            nonce: param("nonce")?.to_owned(),
            signature,
            base: base(path, digest, origin, destination, params),
        })
    }

    pub fn verify(&self, key: &VerifyingKey) -> Result<()> {
        key.verify_strict(self.base.as_bytes(), &self.signature)
            .map_err(|_| Error::unauthorized("the signature is wrong"))
    }
}

#[cfg(test)]
mod tests {
    use axum::http::{HeaderName, HeaderValue};

    use super::*;

    const PATH: &str = "/jmpp/v1/federation";

    fn signed(body: &[u8]) -> (SigningKey, HeaderMap) {
        let key = SigningKey::from_bytes(&[7; 32]);
        let mut headers = HeaderMap::new();
        for (name, value) in sign(&key, "k1", PATH, "a.test", "b.test", body, 1000) {
            headers.insert(HeaderName::from_static(name), HeaderValue::from_str(&value).unwrap());
        }
        (key, headers)
    }

    #[test]
    fn accepts_its_own_signature() {
        let (key, headers) = signed(b"{}");
        let claim = Claim::read(&headers, PATH, "b.test", b"{}", 1010).unwrap();
        assert_eq!((claim.origin.as_str(), claim.key_id.as_str()), ("a.test", "k1"));
        claim.verify(&key.verifying_key()).unwrap();
        let other = SigningKey::from_bytes(&[8; 32]);
        assert!(claim.verify(&other.verifying_key()).is_err());
    }

    #[test]
    fn rejects_tampering() {
        let (key, headers) = signed(b"{}");
        assert!(Claim::read(&headers, PATH, "b.test", b"[]", 1010).is_err(), "body");
        assert!(Claim::read(&headers, PATH, "c.test", b"{}", 1010).is_err(), "destination");
        assert!(Claim::read(&headers, PATH, "b.test", b"{}", 2000).is_err(), "age");

        let elsewhere = Claim::read(&headers, "/other", "b.test", b"{}", 1010).unwrap();
        assert!(elsewhere.verify(&key.verifying_key()).is_err(), "path");

        let mut forged = headers.clone();
        forged.insert(ORIGIN, HeaderValue::from_static("evil.test"));
        let claim = Claim::read(&forged, PATH, "b.test", b"{}", 1010).unwrap();
        assert!(claim.verify(&key.verifying_key()).is_err(), "origin");
    }
}
