# JMPP

XMPP had the right ideas: federation, addresses that look like email, messages, presence and requests as
three kinds of the same thing. It also had XML streams, a dozen extensions for the basics, and messages
that got lost on the way. JMPP keeps the ideas and carries them over plain HTTP and JSON.

```sh
curl https://chat.example/jmpp/v1/stanzas -H "Authorization: Bearer $TOKEN" -d '{
  "id": "St#01", "type": "message", "struct": "jmpp:message",
  "target": "bob@example.org", "data": { "this": "Hello from the hell!" }
}'
```

![A room in the web client](docs/img/room.png)

This repository holds

- **[the specification](spec/README.md)**, with [a map from XMPP](spec/from-xmpp.md) for those who know it;
- **[jmppd](server)**, a server in Rust: one binary, SQLite inside;
- **[jmpp-web](client)**, a web client in Go and Svelte, and a Go package for bots and other clients.

The protocol was first sketched [in 2013](docs/history/protocol-2013.txt) by the author of the
[BlackSmith](https://github.com/alkorgun/blacksmith-2) bot, before Matrix existed, and finished much later.

## What is different from XMPP

- **HTTP all the way.** Send with `POST`, receive with Server-Sent Events or long polling. Any HTTP
  library will do, and any proxy.
- **One log per account.** All devices read it from where they stopped. Offline messages, carbon copies,
  resumption and the archive are one mechanism instead of four extensions.
- **Nothing is lost or doubled.** An acknowledgement means stored, and a stanza may be sent again with
  the same `id`.
- **History is complete.** Edits, reactions and retractions are applied on the server, so a page of
  history needs no afterthoughts.
- **Rooms you stay in.** Membership survives a lost connection. There are roles, invitations, bans and a
  history for newcomers.
- **Federation over HTTPS.** Servers find each other at `/.well-known/jmpp` and sign requests with
  Ed25519 (RFC 9421).

Files, avatars, contacts, typing, reading marks, replies and blocking are part of the core as well.

## Try it

```sh
docker compose up --build
```

Open <http://localhost:8080> and create two accounts, one of them in a private window. To build without
Docker you need Rust, Go and Node.js:

```sh
make
server/target/release/jmppd --registration open &
client/bin/jmpp-web
```

For a server on the internet, see [deploy](deploy/README.md).

## Write a bot

```go
client, _ := jmpp.Discover(ctx, "example.org")
session, _ := client.Login(ctx, "echo", password, "my bot")
client.Listen(ctx, func(s jmpp.Stanza) {
	if s.Struct == "jmpp:message" && s.Author() != session.Address {
		client.Say(ctx, s.Source, s.Data.Text("this"))
	}
})
```

[A bigger example](client/examples/blacksmith) is a small remake of the BlackSmith bot, coloured console
included. It sits in rooms and answers to `!help`, `!test`, `!ping` and a few more.

## Status

Young. The specification is a draft, and there is one implementation of it. The tests run the examples of
the specification against the server, but nobody has run it in earnest yet. In particular:

- **There is no end-to-end encryption.** Those who run a server can read its messages.
- There are no calls and no push notifications for phones.
- One server is one process with one SQLite database.
- An account cannot be moved to another server or deleted by its owner.

## Development

```
spec/       the protocol
server/     jmppd       src/router is where stanzas are handled
client/     Go package, jmpp-web
client/ui/  Svelte      src/lib/chat.svelte.ts holds the state
deploy/     production setup
```

`make test` and `make lint` run what CI runs. See [CONTRIBUTING](CONTRIBUTING.md).

## License

[MIT](LICENSE)
