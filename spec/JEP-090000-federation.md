# JEP-090000: Federation

Servers deliver stanzas to each other with the same HTTP that clients use, and prove their identity with
signatures. The trust comes from HTTPS: whoever controls
`https://<domain>/.well-known/jmpp` speaks for the domain.

## Discovery

The [discovery document](JEP-010000-service.md#discovery) of the other domain gives the base of its API
and its public keys, raw Ed25519 in Base64. It MAY be cached for up to a day. When a signature names an
unknown key, the document is fetched again, but not more often than every 30 seconds. To rotate a key,
publish the new one next to the old one a day before using it.

The domain comes from users, so a server MUST NOT let it lead into its own network. It MUST refuse to
connect to private, loopback and link-local addresses, checking the address that it actually connects to,
and MUST NOT follow redirects.

## Requests

`POST <api>/federation` with up to 50 stanzas:

```text
{ "stanzas": [ … ] }
```

The answer has the same shape and one stanza for each, in the same order: an acknowledgement, a result
or an error. The receiver processes them one after another.

`source` and `target` are required. The domain of `source` MUST be the origin of the request, and that of
`target` the receiver. Nobody relays.

## Signatures

Requests are signed according to RFC 9421 (HTTP Message Signatures) with a fixed profile:

```text
POST /jmpp/v1/federation HTTP/1.1
Content-Type: application/json
Content-Digest: sha-256=:…:
JMPP-Origin: example.org
JMPP-Destination: example.net
Signature-Input: jmpp=("@method" "@path" "content-digest" "jmpp-origin" "jmpp-destination");created=1798027200;nonce="…";keyid="ed25519-1";alg="ed25519"
Signature: jmpp=:…:
```

The label, the components and their order MUST be exactly these. `JMPP-Destination` takes the place of
`@authority`, which reverse proxies are prone to change. The receiver refuses with 401 if

- `JMPP-Destination` is not its own domain,
- `Content-Digest` does not match the body,
- `created` is more than 300 seconds away from its clock,
- it has seen the `nonce` from this origin in the last ten minutes,
- the signature does not verify with the key `keyid` of the origin.

## Delivery

Durable stanzas and the steps of the [contact handshake](JEP-050000-presence.md#contacts) go through a
persistent queue, one per domain and in order. If the other server cannot be reached or reports a
transient [error](JEP-030000-errors.md), the sender tries again with growing pauses and gives up after
about three days. Repetitions are harmless, as every stanza has an `id`.

An `iq`, and everything sent to a room on another server, is passed on at once, and the client gets the
answer or the error of the other server. Ephemeral stanzas are sent once and forgotten.

The `time` of the first server is kept unless it is in the future.

## Presence

When a device comes online, its server asks the servers of its contacts with a `probe`, and the
answer to the probe is the presence:

```json
{
  "id": "0197a1b2-0000-7000-8000-000000000008",
  "type": "presence",
  "struct": "jmpp:presence",
  "source": "alice@example.org",
  "target": "bob@example.net",
  "data": { "type": "probe" }
}
```

A server MUST answer probes from contacts only.

## Rooms

A room sends every member a copy, addressed individually. The server of the member accepts it only if the
member has joined, and answers `forbidden` otherwise. The room then removes the member. That way a
membership that only one side remembers heals by itself.
