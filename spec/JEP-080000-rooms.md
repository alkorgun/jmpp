# JEP-080000: Rooms

A room is an address with a log, a description and a list of members. Membership belongs to the
account and lasts until it is ended; going offline changes nothing. Rooms do not relay presence.

## The room

| Field | Meaning |
|---|---|
| `name` | up to 100 characters |
| `topic` | up to 1000 characters |
| `access` | `open` to everybody, or `invite` (the default) |
| `listed` | whether the server lists the room publicly; false by default |
| `members` | how many there are; read-only |

An outsider gets `not-found` when asking about a room that is neither open nor listed.

## Roles

| Role | May |
|---|---|
| `owner` | do everything, also to other owners; destroy the room |
| `admin` | change the description, invite, retract messages, manage those below |
| `member` | write; invite, if the room is open |
| `visitor` | read |
| `banned` | nothing, not even join |

## Requests

All of them are `iq` stanzas addressed to the room, apart from `#list`, which goes to a server. All but
`#create` work across servers.

| `struct` | `type` | `data` | Result |
|---|---|---|---|
| `jmpp:room#list` | get | | descriptions of the listed rooms |
| `jmpp:room#create` | set | description | description and `role` |
| `jmpp:room#join` | set | `nick`, optional | description and `role` |
| `jmpp:room#leave` | set | | `null` |
| `jmpp:room#members` | get | | list of `{address, nick, role}` |
| `jmpp:room#config` | set | parts of the description | description |
| `jmpp:room#role` | set | `this`, `role`, `reason` | `null` |
| `jmpp:room#invite` | set | `this`, `note` | `null` |
| `jmpp:room#destroy` | set | | `null` |

```json
{
  "id": "St#40",
  "type": "iq",
  "struct": "jmpp:room#create",
  "target": "#talks@example.org",
  "data": { "type": "set", "name": "Talks", "access": "open", "listed": true }
}
```

```json
{
  "id": "St#41",
  "type": "iq",
  "struct": "jmpp:room#role",
  "target": "#talks@example.org",
  "data": { "type": "set", "this": "bob@example.org", "role": "visitor", "reason": "Too loud" }
}
```

The role `none` removes a member or lifts a ban. The last owner can leave only after making somebody
else an owner, or destroy the room.

## What members receive

A message goes to the address of the room. The room passes it on under its own address and tells who
wrote it:

```json
{
  "id": "St#42",
  "type": "message",
  "struct": "jmpp:message",
  "source": "#talks@example.org",
  "target": "alice@example.org",
  "time": "2026-12-23T12:00:00.000Z",
  "seq": 77,
  "data": {
    "type": "groupchat",
    "author": "bob@example.org",
    "nick": "Bobby",
    "this": "Hi all"
  }
}
```

`source` stays what the server can vouch for; `author` is what the room claims. Members always see real
addresses. There are no anonymous rooms, because moderation is hard enough without them.

The author gets the message back like everybody else, with the `id` it was sent with.

Everything else that happens is told with `jmpp:notify:room`:

```json
{
  "id": "0197a1b2-0000-7000-8000-000000000006",
  "type": "notification",
  "struct": "jmpp:notify:room",
  "source": "#talks@example.org",
  "target": "alice@example.org",
  "time": "2026-12-23T12:05:00.000Z",
  "seq": 78,
  "data": {
    "type": "banned",
    "who": "eve@example.net",
    "nick": "eve",
    "by": "alice@example.org",
    "author": "alice@example.org",
    "role": "banned",
    "reason": "Spam"
  }
}
```

| `type` | Meaning |
|---|---|
| `created`, `joined`, `left` | `who` did it |
| `kicked`, `banned`, `unbanned` | `by` did it to `who` |
| `role` | `by` made `who` a `role` |
| `config` | `by` changed the description; the new one is in `this` |
| `destroyed` | `by` destroyed the room |

An invitation arrives in a conversation with the room, which is not joined yet:

```json
{
  "id": "0197a1b2-0000-7000-8000-000000000007",
  "type": "notification",
  "struct": "jmpp:notify:invite",
  "source": "#talks@example.org",
  "target": "carol@example.org",
  "time": "2026-12-23T12:10:00.000Z",
  "seq": 5,
  "data": {
    "author": "alice@example.org",
    "nick": "Alice",
    "name": "Talks",
    "topic": "",
    "this": "You will like it here"
  }
}
```
