# JEP-030000: Errors

There is one structure for all errors, whether they answer a request or arrive later:

```json
{
  "id": "St#02",
  "type": "error",
  "struct": "jmpp:error",
  "source": "bob@example.org",
  "target": "alice@example.org",
  "data": { "code": 404, "reason": "not-found", "text": "there is no bob@example.org" }
}
```

`id` is that of the stanza that has failed. `source` is the address that it was meant for.

`reason` is for programs and `text` for people. A client that does not know a `reason` goes by the
`code`, which follows HTTP:

| `code` | `reason` | Meaning |
|---|---|---|
| 400 | `bad-request` | malformed |
| 401 | `unauthorized` | no session, or a wrong password |
| 403 | `forbidden` | not allowed |
| 404 | `not-found` | no such account, room or message |
| 409 | `conflict` | the name or `id` is taken, or the state does not permit it |
| 410 | `gone` | was there, but is not any more |
| 413 | `too-large` | over a limit or a quota |
| 429 | `rate-limited` | too fast; `Retry-After` tells how long to wait |
| 500 | `internal` | the server is at fault |
| 501 | `unsupported` | unknown structure |
| 502 | `remote-unavailable` | the other server cannot be reached |
| 504 | `remote-timeout` | the other server has not answered |

Errors with 429 and 5xx other than 501 are transient: the same stanza may be sent again.

## Late errors

A message to another server is acknowledged before it is delivered. If delivery fails for good, the
error is written to the sender's log with the `id` of the message, and the message gets `failed` in
its [state](JEP-040000-messages.md#state).
