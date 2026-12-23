# From XMPP to JMPP

XMPP got the big things right: federation, addresses that look like email, three kinds of stanzas, and
extensions as a matter of course. JMPP keeps all of that. What it changes is what hurt in practice.

## The same thing under another name

| XMPP | JMPP |
|---|---|
| `<message/>`, `<presence/>`, `<iq/>` | `type`: `message`, `presence`, `iq` |
| `xmlns` | `struct` |
| `from`, `to` | `source`, `target` |
| JID | address |
| XEP | JEP |
| SRV records, host-meta | `/.well-known/jmpp` |
| SASL, resource binding | `POST /sessions` |
| stream | `GET /stream` |
| Server Dialback, SASL EXTERNAL | signed requests |
| roster, subscription | contacts, the same handshake with fewer states |
| MUC (XEP-0045) | rooms |

## What was an extension is the core

| XEP | In JMPP |
|---|---|
| 0030 Service Discovery | `jmpp:info` |
| 0054, 0084 vCard, Avatars | `jmpp:profile` |
| 0124, 0206 BOSH | the transport itself |
| 0160 Offline Messages | the log |
| 0184, 0333 Receipts, Chat Markers | acknowledgements and `#read` |
| 0191 Blocking | `jmpp:block` |
| 0198 Stream Management | `Last-Event-ID` |
| 0199 Ping | `jmpp:ping` |
| 0280 Message Carbons | the log |
| 0308, 0424, 0444, 0461 Correction, Retraction, Reactions, Replies | `#edit`, `#retract`, `#react`, `reply` |
| 0313 Message Archive Management | the log and `jmpp:archive` |
| 0359 Stable Stanza IDs | `id` |
| 0363 HTTP File Upload | `jmpp:bin:send` |
| 0430 Inbox | `jmpp:inbox` |

## Work on the errors

**A stream of XML is hard to parse and harder to resume.** Any HTTP library is a JMPP library, `curl`
included. A dropped connection loses nothing, because nothing depends on the connection.

**Messages got lost.** In XMPP a message is gone unless both sides support stream management, and
duplicated if they do it wrong. Here every stanza is acknowledged once it is stored, and repeating it is
harmless.

**Several devices need four extensions.** Carbons, archive, offline storage and stream management solve
the same problem from four sides and disagree about the details. One log per account replaces them.

**Ids were an afterthought.** An `id` of XMPP is unique for a stream, so corrections, reactions and the
archive had to invent others. Here it is unique within the conversation, and servers enforce that.

**History comes without its corrections.** A page of an XMPP archive does not tell that a message on it was
corrected later. Here the server applies operations to the message.

**Presence tells too much.** It reveals devices, their number and their software, and priorities decide
who gets a message. Here an account has one presence, and all devices get everything.

**Subscription has nine states.** Almost nobody wants a one-way subscription. Here there are three.

**Being in a room depends on being online.** In a MUC a lost connection means leaving, and every arrival is
broadcast to all. Here membership lasts, and rooms do not relay presence.

**Requests to devices.** An `iq` could go to somebody's device and never be answered. Here only servers
answer, in the response to the same HTTP request.

**Errors come in two shapes** with conditions, types and optional texts. Here there is one, and its codes
are known from HTTP.

## What is lost

- Transports other than HTTP.
- Anonymous rooms.
- One-way subscriptions and directed presence.
- Direct communication between devices, and with it peer-to-peer file transfer.
- End-to-end encryption. It is not specified yet, while OMEMO exists. If you need it today, use XMPP.
- More than twenty-five years of clients, servers and people who know them.

## Changes to the draft of 2013

- The transport is HTTP instead of a bare TCP connection.
- `source`, `time`, `seq` and `state` are new.
- An `id` like `St#01` still is valid. The mark generated at startup is too short to be unique, though.
- Of the three variants of errors, the first one stayed, with `reason` added and under the name
  `jmpp:error`.
- The answer to a request for binary data holds a `url` instead of a host and a port.
- Greetings (`greet`) and calls are gone for now.
