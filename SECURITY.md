# Security

Please report vulnerabilities privately through **Security → Report a vulnerability** on GitHub, not in
a public issue.

Only the latest version gets fixes.

## What to expect of JMPP

- Messages are encrypted on the way by TLS, but **not end to end**. The operators of the servers involved can
  read them.
- Passwords are stored as Argon2id hashes, session tokens as SHA-256 hashes.
- The web client keeps the token in a cookie that scripts cannot read.
- Whoever knows the address of an uploaded file can download it. The address holds 256 random bits.
- Servers trust HTTPS: whoever can get a certificate for a domain can speak for it.
- Members of a room, and their servers, see the addresses of all other members.
