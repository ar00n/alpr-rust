#!/usr/bin/env bash
# Build & publish image ke GHCR tanpa bergantung pada GitHub Actions.
#
# Dipakai kalau Actions tidak tersedia (mis. masalah billing) atau untuk
# mem-publish versi lokal lebih cepat.
#
#   GHCR_TOKEN=<PAT dengan scope write:packages> ./tools/publish_images.sh
#   ./tools/publish_images.sh --build-only          # hanya build, tidak push
#   REGISTRY=ghcr.io OWNER=baguskp TAG=latest ./tools/publish_images.sh
#
# Login interaktif (tanpa GHCR_TOKEN):
#   echo "$PAT" | docker login ghcr.io -u <username> --password-stdin

set -euo pipefail

REGISTRY="${REGISTRY:-ghcr.io}"
OWNER="${OWNER:-baguskp}"
REPO="${REPO:-alpr-rust-indonesia}"
TAG="${TAG:-latest}"
BUILD_ONLY=0

for arg in "$@"; do
  case "$arg" in
    --build-only) BUILD_ONLY=1 ;;
    *) echo "argumen tidak dikenal: $arg"; exit 2 ;;
  esac
done

# path proyek relatif terhadap lokasi script
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
COMPONENTS=(backend frontend alpr-ocr)

echo "registry : $REGISTRY"
echo "owner    : $OWNER"
echo "tag      : $TAG"
echo "komponen : ${COMPONENTS[*]}"

for component in "${COMPONENTS[@]}"; do
  image="$REGISTRY/$OWNER/$REPO/$component:$TAG"
  echo
  echo "== build $component -> $image =="
  docker build -t "$image" "$ROOT/$component"
done

if [ "$BUILD_ONLY" -eq 1 ]; then
  echo
  echo "selesai (build-only, tidak ada yang di-push)."
  exit 0
fi

if [ -n "${GHCR_TOKEN:-}" ]; then
  echo
  echo "== login ke $REGISTRY =="
  echo "$GHCR_TOKEN" | docker login "$REGISTRY" -u "${GHCR_USER:-$OWNER}" --password-stdin
else
  # tanpa token: pastikan sudah login sebelumnya
  if ! grep -q "$REGISTRY" "${HOME}/.docker/config.json" 2>/dev/null; then
    echo "BELUM LOGIN ke $REGISTRY dan GHCR_TOKEN tidak diset." >&2
    echo "Jalankan: echo \$PAT | docker login $REGISTRY -u <user> --password-stdin" >&2
    exit 1
  fi
fi

for component in "${COMPONENTS[@]}"; do
  image="$REGISTRY/$OWNER/$REPO/$component:$TAG"
  echo "== push $image =="
  docker push "$image"
done

echo
echo "selesai. Di server tujuan: docker compose -f docker-compose.prod.yml pull && up -d"
