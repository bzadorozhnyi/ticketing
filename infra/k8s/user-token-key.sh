#!/usr/bin/env bash
# The key pair of the gateway's user token (ADR 0020): the private half in the Secret user-token-key, for the gateway
# only, the public one in the ConfigMap user-token-keys, for the services that check the token.
#   ensure  makes the pair when there is none and publishes its public half; deploy.sh runs it
#   rotate  replaces the pair while requests keep coming; safe to run again after a failure
set -euo pipefail

cluster=ticketing
config=$(mktemp)
trap 'rm -f "$config"' EXIT
kind get kubeconfig --name "$cluster" > "$config"

k() {
  kubectl --kubeconfig "$config" -n ticketing "$@"
}

# From the node's image: macOS ships LibreSSL, which cannot make an Ed25519 key.
openssl() {
  docker exec -i "$cluster-control-plane" openssl "$@"
}

store() {
  k create secret generic user-token-key --from-literal=private="$1" --dry-run=client -o yaml | k apply -f -
}

current() {
  k get secret user-token-key -o jsonpath='{.data.private}' | base64 -d
}

# The last 32 bytes of the DER are the key itself; in base64url it is the `x` of a JWK.
public_of() {
  base64 -d <<< "$1" | openssl pkey -inform DER -pubout -outform DER | tail -c 32 | base64 | tr '+/' '-_' | tr -d '='
}

publish() {
  local list
  list=$(printf '"%s",' "$@")
  k create configmap user-token-keys --from-literal=AUTH__USER_TOKEN_PUBLIC_KEYS="[${list%,}]" --dry-run=client -o yaml |
    k apply -f -
}

restart() {
  k rollout restart "${@/#/deployment/}"
  for name in "$@"; do
    k rollout status "deployment/$name" --timeout=300s
  done
}

case "${1:-}" in
  ensure)
    if ! k get secret user-token-key > /dev/null 2>&1; then
      new=$(openssl genpkey -algorithm ed25519 -outform DER | base64)
      store "$new"
    fi
    public=$(public_of "$(current)")
    if ! k get configmap user-token-keys -o yaml 2> /dev/null | grep -qF -- "$public"; then
      publish "$public"
    fi
    ;;
  rotate)
    old=$(public_of "$(current)")
    new=$(openssl genpkey -algorithm ed25519 -outform DER | base64)
    public=$(public_of "$new")
    # The services learn the new key before the gateway signs with it.
    publish "$old" "$public"
    restart booking seat-hold
    store "$new"
    restart gateway
    # A gateway pod that is going away signs for up to 30 s more, and its last token is accepted for 65 s.
    sleep 100
    publish "$public"
    restart booking seat-hold
    ;;
  *)
    echo "usage: $0 ensure|rotate" >&2
    exit 2
    ;;
esac
