# JEP-020000: Binary data

Stanzas do not carry binary data. The parties agree on a transfer with a pair of `bin` stanzas, and the
bytes travel over plain HTTP. A failed agreement is answered with an [error](JEP-030000-errors.md).

## Sending (JEP-020400)

```json
{
  "id": "St#10",
  "type": "bin",
  "struct": "jmpp:bin:send#request",
  "data": { "type": "file", "name": "cat.jpg", "mime": "image/jpeg", "size": 48213 }
}
```

`type` is `file` or `avatar`. An avatar is a PNG, JPEG, WebP or GIF image of at most 1 MiB. `size` is
required and exact.

```json
{
  "id": "St#10",
  "type": "bin",
  "struct": "jmpp:bin:send#answer",
  "source": "example.org",
  "target": "alice@example.org",
  "data": {
    "type": "accept",
    "url": "https://example.org/jmpp/v1/files/5wV…/cat.jpg",
    "token": "k0L…",
    "size": 48213,
    "expires": "2026-12-23T13:00:00.000Z"
  }
}
```

The client sends the bytes with `PUT` to `url`, with `Authorization: Bearer <token>`. This is the
token of the transfer, not that of the session, and it works once. After that `GET` on the same
`url` returns the file to anybody who knows the address. The address MUST hold at least 128 random
bits.

A server MUST make sure that a browser runs nothing it downloads: `X-Content-Type-Options: nosniff`,
and `Content-Disposition: attachment` for everything but well-known media types.

To share a file, attach it to a [message](JEP-040000-messages.md#files). An uploaded avatar takes
effect when its `url` is set in the [profile](JEP-060000-iq.md#profiles).

## Requesting (JEP-020300)

Asks the own server where the data of a given kind is:

```json
{
  "id": "St#11",
  "type": "bin",
  "struct": "jmpp:bin:request#request",
  "data": { "type": "avatar", "this": "alice@example.org" }
}
```

For `avatar`, `this` is an address; for `file`, the URL of a file on this server.

```json
{
  "id": "St#11",
  "type": "bin",
  "struct": "jmpp:bin:request#answer",
  "source": "example.org",
  "target": "alice@example.org",
  "data": {
    "type": "accept",
    "url": "https://example.org/jmpp/v1/files/9hQ…/me.png",
    "name": "me.png",
    "mime": "image/png",
    "size": 20480,
    "hash": "sha-256:9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08"
  }
}
```
