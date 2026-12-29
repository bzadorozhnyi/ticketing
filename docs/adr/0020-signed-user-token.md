# 0020: The gateway signs the user for the services

**Status:** accepted

## Context

A service learns who the caller is from `X-User-Id`, a plain header: whoever can open a connection can be anyone.
The network policies (ADR 0019) decide who can open one, and two gaps remain, both measured in kind:

- mcp is a legitimate caller of booking and seat-hold. From inside its container, a request with a victim's
  `X-User-Id` read the victim's order (TIK-134).
- The policies fail open when kindnet cannot keep up, and a new pod is open for a moment (TIK-136).

The threat model is ADR 0019's: an attacker runs code in one container; the node and the cluster administrator are
trusted. A prompt injection is not this threat: the user comes from the gateway's header, never from the model.

## Decision

- **The gateway sends the user as a signed token**, `X-User-Token`: a JWT with `sub`, `aud` (`ticketing-services`) and
  `exp`, one minute ahead. It is made after the client's own token is checked, and a client's `X-User-Token` never
  passes. One minute is longer than any request with its retries.
- **Ed25519, not a shared secret.** The gateway holds the private key; a service gets the public one, so it can check
  a token and cannot make one.
- **booking and seat-hold's public port take the user from the token only.** A plain `X-User-Id` there means nothing.
  Both allow 5 s between their clock and the gateway's, and do not start without a public key.
- **mcp only passes the token on.** It has no key and does not check it: booking and seat-hold do. This is not the token
  passthrough the MCP rules forbid (ADR 0017): the client's token still ends at the gateway, and this one is made for
  the services behind it.
- **Only routes whose upstream acts for a user get a token**: holds, orders and `/mcp`. catalog does not need one, so
  it never holds one.
- **`/internal` stays on `X-User-Id`.** booking's saga calls seat-hold in the background, minutes after the request,
  when its token has expired. That port is guarded by the policy that lets only the saga in.
- **The key is made once in the cluster** by `deploy.sh`, like the gateway's JWT secret, and only the gateway mounts it.
- **It is replaced without a pause** by `infra/k8s/user-token-key.sh rotate`: the services accept a list of keys, so they
  learn the new one first, then the gateway signs with it, then they forget the old one.
- **Two releases.** First the gateway and mcp send the token and nobody checks it, then the services require it. In one
  release a new booking would refuse the requests of a gateway pod that is not replaced yet.

| Option | Why not |
|---|---|
| Trust mcp and keep `X-User-Id` | Honest and free, but the attack from mcp was reproduced, and the services would depend on the network policies alone |
| HS256 with a shared secret | No `cryptography` in booking, but every service that checks a token could then make one for any user |
| Pass the client's own token on | It lives 15 minutes and opens the public edge; mcp must not receive it (token passthrough) |
| mTLS or a service mesh | Proves "this is mcp", not "this is user X" (ADR 0019) |

## Consequences

- **It does not limit a compromised gateway**, which holds the key and signs what it likes. ADR 0019 first said it
  would; it was wrong. That would take a separate issuer whose tokens the services check themselves.
- **A compromised mcp can still act for the users who are using it**: a token that passes through works for a minute.
  What it loses is naming any user it wants.
- **The user's identity no longer rests on the network policies**, which open for seconds when the node is starved
  (ADR 0019). `/internal`, the databases, RabbitMQ and Valkey still rest on them alone.
- Measured in kind from inside mcp: a victim's `X-User-Id` and a token signed with the repository's key got 401 from booking
  and seat-hold; a real token read the victim's order until its end and got 401 after it. The switch to checking under
  6 buyers: 240 of 240 orders confirmed. A rotation under the same buyers: 750 of 750.
- `X-User-Id` still travels beside the token. mcp binds a payment question to it, and the saga names the user with it.
- Signing takes 13 µs per request in the gateway, a check 30 µs in seat-hold and 105 µs in Python (medians).
- An unusable key stops the gateway's start, not every request.
- In compose the key is in the repository, so any container there can still sign a token, and reach `/internal`.
