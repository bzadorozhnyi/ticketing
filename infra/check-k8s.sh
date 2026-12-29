#!/usr/bin/env bash
# Checks infra/k8s without deploying it: every phase must render, and an empty kind cluster running the node image
# of kind-cluster.yaml must accept every object in a server-side dry run, where the API server rejects an unknown
# field or an invalid value and stores nothing. It does not build images or start a pod.
set -euo pipefail

cd "$(dirname "$0")/k8s"
cluster=ticketing-check
image=$(grep -o 'kindest/node:[^ ]*' kind-cluster.yaml)
phases=(metrics-server platform policies observability migrations seed apps edge)

# observability reads its config files from infra/observability, outside its own directory.
render() {
  kubectl kustomize --load-restrictor=LoadRestrictionsNone "$1"
}

for phase in "${phases[@]}"; do
  render "$phase" > /dev/null
done

# A kubeconfig of its own, so the current kubectl context stays on whatever cluster it was.
KUBECONFIG=$(mktemp)
export KUBECONFIG
trap 'kind delete cluster --name "$cluster"; rm -f "$KUBECONFIG"' EXIT
kind create cluster --name "$cluster" --image "$image" --wait 120s

# A dry run creates nothing, so the namespace every other object lives in has to exist for real,
# and so do the Gateway API and Envoy Gateway kinds that edge uses and CloudNativePG's Cluster in platform.
kubectl apply -f platform/namespace.yaml
edge/install-envoy-gateway.sh
cnpg/install-cnpg.sh
for phase in "${phases[@]}"; do
  render "$phase" | kubectl apply --dry-run=server --validate=strict -f -
done
