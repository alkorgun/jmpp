# JEP-010000: HTTP

There is no connection to set up and no state to lose. Every request stands on its own and carries
its credentials. JMPP MUST run over HTTPS, except on private networks.

## Discovery

`GET https://<domain>/.well-known/jmpp` tells where everything else is:

```text
{
  "domain": "example.org",
  "api": "https://chat.example.org/jmpp/v1",
  "versions": ["1"],
  "server": { "name": "jmppd", "version": "0.1.0" },
  "registration": true,
  "limits": { "stanza": 65536, "file": 52428800 },
  "keys": [{ "id": "ed25519-1", "alg": "ed25519", "key": "…" }]
}
```

`domain` MUST be the domain that was asked. Paths below are relative to `api`. The `keys` are for
[other servers](JEP-090000-federation.md).

## Requests

| Request | Purpose | Success |
|---|---|---|
| `POST /accounts` | create an account and log in | 201 |
| `POST /sessions` | log in | 201 |
| `DELETE /sessions/current` | log out | 204 |
| `POST /stanzas` | send a stanza | 200 and the answer |
| `GET /stream` | receive stanzas | a stream or a list |
| `PUT /files/{id}/{name}` | [upload](JEP-020000-binary.md) | 201 |
| `GET /files/{id}/{name}` | download | the file |

A failed request is answered with an [error stanza](JEP-030000-errors.md) whose code is the HTTP
status.

## Sessions

Both `/accounts` and `/sessions` take a user name, with or without the domain, a password, and
optionally a name for the device:

```text
{ "user": "alice", "password": "correct horse battery staple", "resource": "phone" }
```

and answer with

```text
{ "address": "alice@example.org", "session": "0197…", "token": "wJ3a…" }
```

Every other request carries `Authorization: Bearer <token>`. The token is opaque, and it is valid
until the session is closed or has been idle for too long. `jmpp:session` lists sessions and closes
them, see [JEP-060000](JEP-060000-iq.md#sessions).

## Sending

`POST /stanzas` takes one stanza and answers with one that has the same `id`:

- an `iq` or `bin` with its result;
- anything else with an acknowledgement;
- an error.

```json
{
  "id": "St#01",
  "type": "service",
  "struct": "jmpp:service#ack",
  "time": "2026-12-23T12:00:00.000Z",
  "seq": 42
}
```

An acknowledgement means that the server has stored the stanza and will deliver it. `seq` is present
if the stanza is in the sender's own log already. If no answer arrives, the client repeats the
request with the same `id`.

## The log

Every account has one log. Everything durable that concerns the account goes there, including what
its own devices send, and gets the next `seq`. Numbers only grow; there may be gaps.

All devices read the same log, each from its own position. This single mechanism does the work of
offline messages, carbon copies, stream management and the message archive.

| Durable | Ephemeral |
|---|---|
| `jmpp:message` and its operations, apart from `#typing` | `jmpp:message#typing` |
| structures from outside this specification | `jmpp:presence` |
| `jmpp:notify:room`, `jmpp:notify:invite` | other notifications |
| errors about messages that could not be delivered | |

Ephemeral stanzas have no `seq`. They reach the devices that are connected and are then forgotten.

## Receiving

`GET /stream` delivers the log from a position on, and ephemeral stanzas as they happen. The client
names the last `seq` it has processed in the `Last-Event-ID` header or, if there is none, in the
parameter `after`.

### As a stream

The response is a stream of Server-Sent Events, one stanza each. The `id` of the event is the `seq`:

```text
id: 43
event: stanza
data: {"id":"St#02","type":"message","struct":"jmpp:message",…}
```

An `EventSource` in a browser reconnects and resumes by itself. The server sends a comment at least
every 30 seconds; a client that has heard nothing for a minute SHOULD reconnect.

### By long polling

With `Accept: application/json` the server answers once there is news or after `wait` seconds:

```text
GET /stream?after=42&wait=30

{ "stanzas": […], "seq": 45 }
```

`seq` is the value for the next `after`. Ephemeral stanzas between two requests may be lost.

### The beginning

The first stanza is always a greeting. The presence of all contacts follows.

```json
{
  "id": "0197a1b2-0000-7000-8000-000000000001",
  "type": "service",
  "struct": "jmpp:service#ready",
  "source": "example.org",
  "target": "alice@example.org",
  "seq": 42,
  "data": { "resumed": true, "session": "0197a1b2-0000-7000-8000-000000000002" }
}
```

`resumed` is false if the client has named no position, or one that is unknown or too far behind. The
stream then begins at the end of the log, which is `seq`, and the client fetches its
[inbox](JEP-060000-iq.md#inbox) instead of catching up event by event.
