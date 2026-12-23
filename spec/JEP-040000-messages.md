# JEP-040000: Messages

```json
{
  "id": "St#03",
  "type": "message",
  "struct": "jmpp:message",
  "target": "bob@example.org",
  "data": {
    "type": "chat",
    "mime": "text/plain",
    "this": "Hello from the hell!",
    "reply": "St#02"
  }
}
```

| `data` | Meaning |
|---|---|
| `type` | `chat` (the default), `normal` for a message outside a chat, `groupchat` in rooms; servers set the latter |
| `mime` | `text/plain` (the default) or `text/markdown` |
| `this` | the text |
| `reply` | the `id` of the message this one answers |
| `files` | see below |

There has to be text or at least one file. HTML is not allowed.

## Files

Up to ten [uploaded](JEP-020000-binary.md) files. `url`, `name`, `mime` and `size` are required, `hash`,
`width` and `height` are welcome:

```json
{
  "id": "St#04",
  "type": "message",
  "struct": "jmpp:message",
  "target": "bob@example.org",
  "data": {
    "files": [
      {
        "url": "https://example.org/jmpp/v1/files/5wV/cat.jpg",
        "name": "cat.jpg",
        "mime": "image/jpeg",
        "size": 48213,
        "width": 1200,
        "height": 800
      }
    ]
  }
}
```

A client SHOULD ask before it loads files from other servers, as that reveals its IP address.

## Operations

Operations refer to an earlier message of the same conversation by its `id` in `ref`.

**Edit.** Replaces the text. Only the author may edit.

```json
{
  "id": "St#05",
  "type": "message",
  "struct": "jmpp:message#edit",
  "target": "bob@example.org",
  "data": { "ref": "St#03", "this": "Hello from the shell!" }
}
```

**React.** Replaces all reactions of the sender to the message. There may be up to five of at most 32
bytes each; an empty list takes them back.

```json
{
  "id": "St#06",
  "type": "message",
  "struct": "jmpp:message#react",
  "target": "bob@example.org",
  "data": { "ref": "St#03", "this": ["👍", "🔥"] }
}
```

**Read.** Everything up to and including the message, notice or invitation has been read. In a chat the peer is told; in a
room only the own devices are.

```json
{
  "id": "St#07",
  "type": "message",
  "struct": "jmpp:message#read",
  "target": "bob@example.org",
  "data": { "ref": "St#03" }
}
```

**Typing.** `composing` or `paused`. Ephemeral. A receiver SHOULD forget a `composing` that has not been
repeated for ten seconds.

```json
{
  "id": "St#08",
  "type": "message",
  "struct": "jmpp:message#typing",
  "target": "bob@example.org",
  "data": { "this": "composing" }
}
```

**Retract.** Takes the message back. Only the author may do that, or in a room an admin of a higher rank.
Servers MUST erase the content from every log, along with earlier edits. They SHOULD delete attached
files that they host.

```json
{
  "id": "St#09",
  "type": "message",
  "struct": "jmpp:message#retract",
  "target": "bob@example.org",
  "data": { "ref": "St#03" }
}
```

## State

Servers apply operations to the message in the log, so that a page of
[history](JEP-060000-iq.md#archive) is complete by itself. The outcome is in `state`:

```json
{
  "id": "St#03",
  "type": "message",
  "struct": "jmpp:message",
  "source": "alice@example.org",
  "target": "bob@example.org",
  "time": "2026-12-23T12:00:00.000Z",
  "seq": 43,
  "data": { "type": "chat", "this": "Hello from the shell!" },
  "state": {
    "edited": "2026-12-23T12:01:00.000Z",
    "reactions": { "👍": ["bob@example.org"] }
  }
}
```

| `state` | Meaning |
|---|---|
| `edited` | time of the last edit |
| `reactions` | reaction → addresses |
| `retracted` | time of the retraction; `data` holds no content any more |
| `failed` | the `data` of the [error](JEP-030000-errors.md) that kept the message from being delivered |

The operations are in the log as well, for clients that have the message already. A client that reads
the log may meet an operation whose effect it has seen; applying it once more changes nothing.

## Structures from outside

A message whose `struct` does not begin with `jmpp:` is delivered and logged like any other, but it is
neither counted as unread nor part of the history. Bots and clients may use this for their own ends.
