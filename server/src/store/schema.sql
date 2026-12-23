CREATE TABLE meta (
    key   TEXT PRIMARY KEY,
    value BLOB NOT NULL
) WITHOUT ROWID;

CREATE TABLE accounts (
    address   TEXT PRIMARY KEY,
    password  TEXT NOT NULL,
    name      TEXT,
    bio       TEXT,
    avatar    TEXT,
    created   INTEGER NOT NULL,
    last_seen INTEGER
) WITHOUT ROWID;

CREATE TABLE sessions (
    id        TEXT PRIMARY KEY,
    account   TEXT NOT NULL REFERENCES accounts (address) ON DELETE CASCADE,
    token     BLOB NOT NULL UNIQUE,
    resource  TEXT NOT NULL,
    created   INTEGER NOT NULL,
    last_seen INTEGER NOT NULL
) WITHOUT ROWID;
CREATE INDEX sessions_account ON sessions (account);

-- Every account and every local room owns one log. Clients follow it by seq.
CREATE TABLE logs (
    owner TEXT PRIMARY KEY,
    seq   INTEGER NOT NULL
) WITHOUT ROWID;

CREATE TABLE events (
    owner  TEXT    NOT NULL,
    seq    INTEGER NOT NULL,
    peer   TEXT    NOT NULL, -- the other side of the conversation
    id     TEXT    NOT NULL,
    kind   TEXT    NOT NULL,
    author TEXT    NOT NULL,
    ref    TEXT,             -- the message an edit, retraction or reaction is about
    time   INTEGER NOT NULL,
    stanza TEXT    NOT NULL,
    PRIMARY KEY (owner, seq)
) WITHOUT ROWID;
-- An id names one stanza within a conversation, whoever sent it.
CREATE UNIQUE INDEX events_id ON events (owner, peer, id) WHERE kind <> 'error';
CREATE INDEX events_history ON events (owner, peer, seq) WHERE kind IN ('message', 'notice', 'invite');
CREATE INDEX events_read ON events (owner, peer, author) WHERE kind = 'read';
CREATE INDEX events_ref ON events (owner, peer, ref) WHERE ref IS NOT NULL;

CREATE TABLE conversations (
    owner     TEXT    NOT NULL,
    peer      TEXT    NOT NULL,
    last_seq  INTEGER NOT NULL DEFAULT 0,
    read_seq  INTEGER NOT NULL DEFAULT 0,
    read_id   TEXT,
    peer_seq  INTEGER NOT NULL DEFAULT 0,
    peer_read TEXT,             -- the last message the peer has read
    joined    INTEGER NOT NULL DEFAULT 0, -- rooms only
    hidden    INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (owner, peer)
) WITHOUT ROWID;

CREATE TABLE contacts (
    owner   TEXT    NOT NULL,
    contact TEXT    NOT NULL,
    state   TEXT    NOT NULL CHECK (state IN ('outgoing', 'incoming', 'mutual')),
    name    TEXT,
    note    TEXT,
    since   INTEGER NOT NULL,
    PRIMARY KEY (owner, contact)
) WITHOUT ROWID;

CREATE TABLE blocks (
    owner   TEXT NOT NULL,
    address TEXT NOT NULL,
    PRIMARY KEY (owner, address)
) WITHOUT ROWID;

CREATE TABLE rooms (
    address TEXT PRIMARY KEY,
    name    TEXT    NOT NULL,
    topic   TEXT    NOT NULL DEFAULT '',
    access  TEXT    NOT NULL CHECK (access IN ('open', 'invite')),
    listed  INTEGER NOT NULL,
    created INTEGER NOT NULL
) WITHOUT ROWID;

CREATE TABLE members (
    room   TEXT    NOT NULL REFERENCES rooms (address) ON DELETE CASCADE,
    member TEXT    NOT NULL,
    nick   TEXT    NOT NULL,
    role   INTEGER NOT NULL,
    since  INTEGER NOT NULL,
    PRIMARY KEY (room, member)
) WITHOUT ROWID;

CREATE TABLE invites (
    room    TEXT NOT NULL REFERENCES rooms (address) ON DELETE CASCADE,
    invitee TEXT NOT NULL,
    PRIMARY KEY (room, invitee)
) WITHOUT ROWID;

CREATE TABLE files (
    id      TEXT PRIMARY KEY,
    owner   TEXT    NOT NULL,
    purpose TEXT    NOT NULL,
    name    TEXT    NOT NULL,
    mime    TEXT    NOT NULL,
    size    INTEGER NOT NULL,
    hash    TEXT,             -- set once the bytes are here
    token   BLOB    NOT NULL,
    created INTEGER NOT NULL
) WITHOUT ROWID;
CREATE INDEX files_owner ON files (owner);

-- Stanzas for other servers, written in the transaction that caused them.
CREATE TABLE outbox (
    id      INTEGER PRIMARY KEY AUTOINCREMENT,
    domain  TEXT    NOT NULL,
    stanza  TEXT    NOT NULL,
    created INTEGER NOT NULL
);
CREATE INDEX outbox_domain ON outbox (domain, id);
