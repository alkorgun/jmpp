# JMPP, version 1

JMPP is a federated messaging protocol that keeps the ideas of XMPP and replaces what carries them:
JSON instead of XML, HTTP instead of a long-lived stream. This directory is its specification.

A JEP is a *JMPP Enhancement Proposal*. The numbers and most of the names come from the
[first draft of 2013](../docs/history/protocol-2013.txt).

| JEP | Structures | About |
|---|---|---|
| [000000](JEP-000000-stanzas.md) | – | Addresses and stanzas |
| [010000](JEP-010000-service.md) | `jmpp:service` | HTTP: sessions, sending, streams |
| [020000](JEP-020000-binary.md) | `jmpp:bin` | Files and avatars |
| [030000](JEP-030000-errors.md) | `jmpp:error` | Errors |
| [040000](JEP-040000-messages.md) | `jmpp:message` | Messages, edits, reactions, reading |
| [050000](JEP-050000-presence.md) | `jmpp:presence` | Presence and contacts |
| [060000](JEP-060000-iq.md) | `jmpp:info`, `jmpp:archive`, … | Requests |
| [070000](JEP-070000-notifications.md) | `jmpp:notify` | Notifications from the server |
| [080000](JEP-080000-rooms.md) | `jmpp:room` | Rooms |
| [090000](JEP-090000-federation.md) | – | Servers talking to servers |

[From XMPP to JMPP](from-xmpp.md) maps one protocol onto the other and explains every difference.

## Conventions

MUST, SHOULD and MAY are used as in RFC 2119. Examples are complete stanzas unless they contain `…`.
The tests of the reference server parse all of them and send those that a client may send.

## Status

This is a draft with one implementation. It is versioned by the `v1` in the path of the API:
additions do not change it, incompatible changes do.

Not specified yet, with the names reserved:

- `jmpp:bin:call` (JEP-020500), voice and video calls;
- `jmpp:bin:conn-p2p` (JEP-020200), direct connections between users;
- `jmpp:message#sealed`, end-to-end encryption. **Servers can read messages today.**
- `jmpp:mcp`, enpoint for AI agents.
