# JEP-000000: Addresses and stanzas

## Addresses

| Form | Names |
|---|---|
| `domain.tld` | a server |
| `user@domain.tld` | an account |
| `#room@domain.tld` | a room |

Addresses are ASCII and compared in lower case. The local part has 1 to 64 characters of
`a-z 0-9 . _ -`, begins and ends with a letter, a digit or `_`, and has no two dots in a row. The
domain is a host name; an internationalised one is written in its `xn--` form. Neither ports nor IP
addresses are allowed.

People's names belong in the profile, where any script is welcome. Keeping them out of addresses
means that no two addresses look the same.

A device has no address. Everything sent to an account reaches all of its devices.

## The stanza

Everything that travels is a stanza, a JSON object in UTF-8:

```json
{
  "id": "St#01",
  "type": "message",
  "struct": "jmpp:message",
  "target": "bob@example.org",
  "data": {
    "type": "chat",
    "this": "Hello from the hell!"
  }
}
```

| Field | Written by | Meaning |
|---|---|---|
| `id` | sender | 1 to 64 printable ASCII characters without spaces |
| `type` | sender | `message`, `presence`, `iq`, `bin`, `service`, `notification` or `error` |
| `struct` | sender | the name of the structure of `data`, what XMPP calls `xmlns` |
| `source` | server | the authenticated address of the sender |
| `target` | sender | the address of the receiver; without it, the sender's own server and account |
| `time` | server | when the first server accepted the stanza: RFC 3339, UTC, milliseconds |
| `seq` | server | the position in the log of the reader, see [JEP-010000](JEP-010000-service.md#the-log) |
| `data` | sender | the content |
| `state` | server | what later stanzas did to this message, see [JEP-040000](JEP-040000-messages.md#state) |

A server MUST overwrite or drop fields that are its own to write. In `data`, by convention, `type`
tells variants apart, `this` is the content itself, and `ref` is the `id` of the message concerned.

### Identifiers

The sender picks the `id`. It MUST be unique within the conversation, no matter which side sends;
UUIDv7 is a good choice. The same `id` from the same author means the same stanza, so sending it
again is always safe: the server repeats its answer and does nothing else. An `id` that the other
side has used is refused with `conflict`.

### Structures

A name consists of a namespace, `:`-separated words, and possibly `#` with an operation. Names that
begin with `jmpp:` belong to this specification. Others are free to use and SHOULD begin with a domain
that belongs to their author, as in `example.org:poll`.

Receivers MUST ignore fields that they do not know. Servers MUST pass unknown fields of `data` on.

### Size

A server limits the size of a stanza and announces the limit at `/.well-known/jmpp`. It MUST accept
at least 16 KiB.
