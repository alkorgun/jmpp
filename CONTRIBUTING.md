# Contributing

Issues and pull requests are welcome, in English or in Russian.

## The protocol comes first

Describe a change of the protocol in an issue before writing code: which problem it solves, what the
stanzas look like, and how clients and servers that do not know it get along. A pull request then changes
the [specification](spec/README.md) and the server together.

Every JSON example in the specification is a complete stanza. The tests send it to a real server, so
examples cannot go stale.

## Setting up

You need stable Rust, Go, Node.js LTS and golangci-lint. Then

```sh
make test
make lint
make format
```

Style is whatever rustfmt, gofmt and prettier make of it, and CI checks that.

To work on the interface with live reload, start three things side by side:

```sh
cd server && cargo run -- --registration open
cd client && go run ./cmd/jmpp-web
cd client/ui && npm run dev
```

## Expectations

- Behaviour that a client or another server can notice has a test. Those in `server/tests` start real servers,
  two of them for federation, and take a second or so altogether.
- Nothing from another server or a client is trusted: neither the author, nor the time, nor the size.
- A new dependency needs a reason. The Go module has none so far.
- The database has no migrations yet, as there is no release. From the first one on, a change of
  `schema.sql` comes with one.
