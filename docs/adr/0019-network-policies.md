# 0019: Network policies and a generated gateway secret

**Status:** accepted

## Context

Every service trusts the `X-User-Id` header: the gateway sets it from the token's `sub`, and a service decides what
that user may do from it alone (ADR 0017, `services/gateway/CLAUDE.md`). The `/internal` routes trust their caller
completely: `POST /internal/v1/holds/{id}/confirm` marks a seat sold with no payment, and `/internal` endpoints in
booking and catalog take no identity at all. The whole design rested on one sentence in the README: services "are
reachable only through the gateway".

Nothing enforced that sentence. The cluster had no `NetworkPolicy`, so Kubernetes let any pod open a connection to any
other. Measured in kind from a pod in a namespace of its own, with no token and no secret of ours (TIK-133):

- read any user's order straight from booking (`X-User-Id` set to the victim), and through the MCP server's `get_order`;
- call every `/internal` endpoint: confirm a held seat without paying, read catalog's price, ask booking which orders exist;
- log in to `payment-db` as superuser with the password from the repository (the same password catalog, payment and
  seat-hold share), and read 55,763 charges; the real catalog container reached `payment-db` with its own environment too;
- log in to RabbitMQ with the repository's password and publish a forged "charge succeeded" reply to booking;
- reach Valkey, which has no password.

A second hole: the gateway's HS256 secret was a fixed value in `platform/secrets.yaml`. Anyone who reads the repository
could sign a token for any user and come in through the public edge, where the path is legitimate and nothing on the
network would stop it. Verified: a token forged with the committed secret returned the victim's order through the edge.

**Threat model.** An attacker runs code in one container: through a vulnerable dependency, a bug in a service, or a
foreign pod in the cluster. They see that container's network and environment. They have almost no Kubernetes API
rights (a default service account reads no secrets). The node and the cluster administrator are trusted.

## Decision

- **A default-deny `NetworkPolicy` plus one allow policy per workload** (`infra/k8s/policies`), applied by `deploy.sh`
  right after the namespace, before any pod starts. Each store answers only its own service, that service's
  workers and its migration Job; each HTTP service answers only the callers it has (gateway, and for `/internal` the
  booking saga; the gateway answers only Envoy). Callers are matched by the `app` label, Jobs by
  `batch.kubernetes.io/job-name`, CloudNativePG's instances by `cnpg.io/cluster`, and Envoy by its owning-gateway
  labels. payment's API, Temporal and Grafana keep only the default deny, because nothing in the cluster calls them.
- **seat-hold serves `/internal` on a port of its own**, 8001, and only booking's saga may reach it (TIK-134): one
  process, two listeners, the same state. booking and catalog keep one port: their `/internal` only says which orders
  exist and what seats cost.
- **The gateway's JWT secret is generated once in the cluster** (`openssl rand -base64 48`), as the edge certificate
  already is, and kept out of the repository. An `apply` never resets it; the key lives only in the Secret.
- **The policies are ingress-only.** Egress is left open: a compromised pod can still reach the internet. Egress
  policies would need a rule for DNS and for every legitimate outbound call, a lot of surface for little here.

| Option | Why not (now) |
|---|---|
| Nothing, keep trusting "only through the gateway" | The claim was false; every service and store was open to any pod |
| A signed internal token the services verify | Limits a compromised MCP server, not a compromised gateway, which would hold the key; costs code in four services and key rotation. Not instead of the policies but on top of them: ADR 0020 |
| mTLS or a service mesh | A large component for a one-node kind cluster; proves "this is the MCP server", not "acting as user X", so it does not stop a compromised gateway or MCP server either |
| Egress policies too | Needs a DNS rule and a rule per outbound call; the measured threat is inbound reach between our own pods |

## Consequences

- A pod with no business reason to talk to a service or store can no longer reach it. Re-running the attack after the
  policies: every step from a foreign pod and from inside catalog failed with a connection timeout; a legitimate
  purchase through the edge, the kubelet's probes, Prometheus's targets (all `up`), booking's failover (2 s to a new
  primary, 13 s to healthy, synchronous replication intact) and a migration Job all kept working (TIK-133).
- A forged token made with the repository's secret now returns 401 at the edge; a token issued by the running gateway
  still works. In compose the secret stays the known dev value, so a token forged there still works: see below.
- **An L4 policy sees a port, not a path.** A caller allowed to reach a service reaches its `/internal` routes too.
  seat-hold's port of its own takes `confirm` away from the gateway and the MCP server. Naming any user in
  `X-User-Id`, to read an order whose id they know, hold seats or place orders, is no longer open to the MCP server,
  since the services want a signed token; nothing here limits the gateway, which signs it (ADR 0020).
  booking's saga can confirm a hold without paying, which is its job.
- **A route another service calls moves in two releases.** booking reads any 404 as "no such hold" and fails the order
  for good, so seat-hold first served `/internal` on both ports, and left 8000 once every running saga called 8001.
- **The policies are only as good as kindnet, and it fails open** (TIK-136). It checks each new connection in user
  space, and its rules let a connection through when it does not answer. With kind's limits (0.1 CPU, 50 MiB) and
  3.5 hours after its start it was throttled in about 60 % of periods and took up to 9.8 s to learn of a change. While
  every service was restarted twice under 80 requests a second, a foreign pod opened 590 of 744 connections to the
  databases, RabbitMQ and Valkey, in 52 of 62 seconds. A new pod with a right to connect was refused for up to 7.5 s,
  so new gateway pods answered 503.
- **A restart of kindnet ended that, with either CPU limit**: 0 of 744 with 1 CPU and with 0.1, and no failed request.
  What wore the old process down is not proven. A shortage of memory gives the same failure: in a cluster of its own,
  960 of 960 foreign connections passed with 24 MiB, with 1 CPU as with 0.1, and 0 of 960 with 200 MiB. The live
  process sat at its 50 MiB limit, so `deploy.sh` raises the limits to 1 CPU and 200 MiB, and it uses 54 MiB.
- **The limits do not help when the whole node is starved.** With them, and kindnet up for 2.8 hours, a Rust image built
  on the same laptop during a deploy. Twice, for 6 and 4 seconds, a foreign pod reached all 13 targets, the databases and
  seat-hold's `/internal` port included: 221 of 11,778 connections. kindnet logged `failed to set verdict` 22 times. The
  rollout itself, after the build, let through 1, to a new gateway pod. A policy here is a strong barrier, not a guarantee.
  This is accepted: it takes a build on the machine that runs the cluster, and the user's identity no longer rests on the
  policies (ADR 0020). The databases and `/internal` do.
- **A new pod is still open for a moment** with a healthy kindnet: in the last run a foreign pod opened 3 of 1,320
  connections to services as their pods restarted, and none of 1,320 to the stores, which did not restart. So a port
  that only one caller may use narrows access but does not guarantee it.
- A connection opened before a policy outlives it, so `deploy.sh` applies the policies before any pod exists.
- **The shared database password stays.** After this, catalog cannot reach `payment-db` over the network, but the
  password is still the same everywhere; the network policy is the only barrier between them.
- **compose is left unprotected.** All containers share one Docker network with no equivalent of a NetworkPolicy, and
  its secrets are the known dev values, so every finding above still holds there. The attack was not run in compose,
  but by its configuration it would succeed. compose is for local development; the cluster is where this is addressed.
- The node, and anything on the host network, still reaches every pod (that is how the kubelet's probes and
  `kubectl port-forward` keep working); the cluster administrator is trusted.
