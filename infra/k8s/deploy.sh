#!/usr/bin/env bash
# Builds the services' images, loads them into the kind cluster and applies infra/k8s in order:
# metrics-server, Envoy Gateway, CloudNativePG -> policies -> platform (stores and config) and observability -> migrations -> seed -> apps -> edge, waiting for each before the next.
# Kubernetes keeps no order between resources, so this script does what depends_on did in compose.
set -euo pipefail

cd "$(dirname "$0")"
cluster=ticketing
services=(catalog booking payment seat-hold mcp gateway)

# A new tag for every change, so a Deployment sees a new image and rolls it out.
tag=$(git rev-parse --short HEAD)
if [ -n "$(git status --porcelain -- ../../services)" ]; then
  tag="$tag-$(date +%s)"
fi

kind get clusters | grep -qx "$cluster" || kind create cluster --config kind-cluster.yaml

# A kubeconfig of its own, holding only this cluster: whatever context kubectl is on, nothing lands in another cluster.
KUBECONFIG=$(mktemp)
export KUBECONFIG
trap 'rm -f "$KUBECONFIG"' EXIT
kind get kubeconfig --name "$cluster" > "$KUBECONFIG"

for service in "${services[@]}"; do
  echo "Image ticketing/$service:$tag"
  docker build --quiet --tag "ticketing/$service:$tag" "../../services/$service" >/dev/null
  kind load docker-image "ticketing/$service:$tag" --name "$cluster" >/dev/null
done

# migrations and observability read files from outside their directory (infra/rabbitmq, infra/observability).
render() {
  kubectl kustomize --load-restrictor=LoadRestrictionsNone "$1"
}

# The manifests name images without a tag; this one is what was just built.
with_tag() {
  sed -E "s#image: (ticketing/[a-z-]+)\$#image: \1:$tag#"
}

kubectl apply -k metrics-server
edge/install-envoy-gateway.sh
cnpg/install-cnpg.sh
# kindnet checks every new connection against the policies in user space, and lets it through when it cannot keep up
# (ADR 0019). kind limits it to 0.1 CPU and 50Mi; short of memory it stops checking, whatever its CPU.
kubectl -n kube-system set resources daemonset kindnet --limits=cpu=1,memory=200Mi
kubectl -n kube-system rollout status daemonset kindnet --timeout=120s
# Who may open a connection to whom (ADR 0019), before any pod exists: a connection opened before a policy outlives it.
kubectl apply -f platform/namespace.yaml
kubectl apply -k policies
kubectl apply -k platform

# The gateway's JWT secret, random and made once: whoever reads the repository cannot forge a token and enter through
# the edge as any user (ADR 0019). It is not in platform/secrets.yaml, so an apply never resets it; the key stays in
# the cluster. Created after the namespace (platform) and before apps, which mount it.
if ! kubectl -n ticketing get secret gateway > /dev/null 2>&1; then
  kubectl -n ticketing create secret generic gateway --from-literal=jwt-secret="$(openssl rand -base64 48)"
fi
# The key the gateway signs the user with (ADR 0020), made once like the secret above. openssl comes from the node's
# image: macOS ships LibreSSL, which cannot make an Ed25519 key.
if ! kubectl -n ticketing get secret user-token-key > /dev/null 2>&1; then
  user_token_key=$(docker exec "$cluster-control-plane" openssl genpkey -algorithm ed25519 -outform DER | base64)
  kubectl -n ticketing create secret generic user-token-key --from-literal=private="$user_token_key"
fi

render observability | kubectl apply -f -
for statefulset in $(kubectl -n ticketing get statefulset -o name); do
  kubectl -n ticketing rollout status "$statefulset" --timeout=300s
done
# booking's Postgres: the operator starts the primary, then copies it to each replica.
kubectl -n ticketing wait --for=condition=Ready --timeout=600s cluster --all

# A Job's template cannot change, and every deploy runs its migrations again: delete, then create.
for phase in migrations seed; do
  render "$phase" | kubectl delete --ignore-not-found --wait -f -
  render "$phase" | with_tag | kubectl apply -f -
  kubectl -n ticketing wait --for=condition=complete --timeout=300s job --all
done

kubectl kustomize apps | with_tag | kubectl apply -f -
for deployment in $(kubectl -n ticketing get deployment -o name); do
  kubectl -n ticketing rollout status "$deployment" --timeout=300s
done

# A self-signed certificate for localhost, made once: its key stays in the cluster, never in the repository.
if ! kubectl -n ticketing get secret edge-tls > /dev/null 2>&1; then
  certs=$(mktemp -d)
  openssl req -x509 -newkey rsa:2048 -nodes -days 365 -subj /CN=localhost \
    -addext "subjectAltName=DNS:localhost,IP:127.0.0.1" -keyout "$certs/tls.key" -out "$certs/tls.crt" 2> /dev/null
  kubectl -n ticketing create secret tls edge-tls --cert="$certs/tls.crt" --key="$certs/tls.key"
  rm -rf "$certs"
fi
kubectl apply -k edge
kubectl -n ticketing wait gateway/edge --for=condition=Programmed --timeout=300s
