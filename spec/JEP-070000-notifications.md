# JEP-070000: Notifications

Servers send notifications on their own account; clients cannot.

| `struct` | Durable | Meaning |
|---|---|---|
| `jmpp:notify:roster` | no | an entry of the contact list has changed |
| `jmpp:notify:profile` | no | a contact on the same server, or the account itself, has a new profile |
| `jmpp:notify:room` | yes | something has happened in a room |
| `jmpp:notify:invite` | yes | an invitation to a room |

Notifications that are not durable only say that something is out of date. A client that has been away
fetches the contact list anew instead.

```json
{
  "id": "0197a1b2-0000-7000-8000-000000000004",
  "type": "notification",
  "struct": "jmpp:notify:roster",
  "target": "alice@example.org",
  "data": { "contact": "bob@example.org", "state": "mutual" }
}
```

`state` is one of `outgoing`, `incoming`, `mutual` and `renamed`, or `null` if the entry is gone.

```json
{
  "id": "0197a1b2-0000-7000-8000-000000000005",
  "type": "notification",
  "struct": "jmpp:notify:profile",
  "source": "bob@example.org",
  "target": "alice@example.org",
  "data": { "this": { "name": "Bob", "bio": null, "avatar": null } }
}
```

The notifications of rooms are described in [JEP-080000](JEP-080000-rooms.md#what-members-receive).
