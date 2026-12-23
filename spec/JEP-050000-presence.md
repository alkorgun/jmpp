# JEP-050000: Presence and contacts

## Presence

A device is online while it has a stream open, and a short grace period longer. It does not have to
announce anything. It may tell more:

```json
{
  "id": "St#20",
  "type": "presence",
  "struct": "jmpp:presence",
  "data": { "type": "available", "show": "dnd", "this": "Writing a protocol" }
}
```

`show` is one of `chat`, `online` (the default), `away`, `xa` and `dnd`. `this` is a status text of at
most 200 characters.

An account has one presence, however many devices it has. The server combines them: the first `show` of
`dnd`, `chat`, `online`, `away`, `xa` that a device reports, and the latest text. How many devices there
are and what they are is nobody else's business.

Contacts and the account's own devices get the presence whenever it changes:

```json
{
  "id": "0197a1b2-0000-7000-8000-000000000003",
  "type": "presence",
  "struct": "jmpp:presence",
  "source": "alice@example.org",
  "target": "bob@example.org",
  "data": { "type": "unavailable", "last": "2026-12-23T12:30:00.000Z" }
}
```

## Contacts

Being contacts is mutual: both see each other's presence, or neither does. One asks, with an optional
note:

```json
{
  "id": "St#21",
  "type": "presence",
  "struct": "jmpp:presence",
  "target": "bob@example.org",
  "data": { "type": "subscribe", "this": "Hi, we met at the conference" }
}
```

The other answers with `subscribed` or `unsubscribed`:

```json
{
  "id": "St#22",
  "type": "presence",
  "struct": "jmpp:presence",
  "target": "bob@example.org",
  "data": { "type": "subscribed" }
}
```

`unsubscribed` also ends an existing contact and withdraws a request. Asking somebody who has asked
already is the same as agreeing.

Every step changes the contact lists of both and is told to their devices with
[`jmpp:notify:roster`](JEP-070000-notifications.md). An entry is in one of three states:

| Own step | State | Step of the other |
|---|---|---|
| `subscribe` → | `outgoing` | `subscribed` → `mutual` |
| `subscribed` → `mutual` | `incoming` | ← `subscribe` |
| `unsubscribed` → no entry | `mutual` | `unsubscribed` → no entry |

Messages do not require being contacts. Whoever is a nuisance can be
[blocked](JEP-060000-iq.md#blocking).
