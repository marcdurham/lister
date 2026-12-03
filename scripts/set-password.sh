#!/usr/bin/env bash
# Set a Lister account's password directly on the server, e.g. to get back into a
# locked-out admin account. Runs `lister-backend set-password` inside the running app
# container over SSH, using SSH_USER / DEPLOYMENT_HOST (and REMOTE_DIR) from deploy.env.
#
# The password is prompted for (not echoed) and sent over SSH on stdin, so it never shows
# up in shell history or process lists. The account is logged out of every session.
#
# Usage: scripts/set-password.sh <email>
#
# Against a local dev database instead: cd backend && cargo run -- set-password <email>
# (then type the password and press Enter).
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

if [[ $# -ne 1 ]]; then
  echo "usage: $0 <email>" >&2
  exit 2
fi
email="$1"

if [[ ! -f deploy.env ]]; then
  echo "deploy.env not found. Copy deploy.env.example to deploy.env and fill it in." >&2
  exit 1
fi
# Pull just the connection settings out of deploy.env (literal KEY=value lines).
setting() {
  local value
  value="$(grep -E "^[[:space:]]*$1=" deploy.env | tail -n1 | cut -d= -f2- | tr -d '\r')" || true
  value="${value#\"}"; value="${value%\"}"; value="${value#\'}"; value="${value%\'}"
  printf '%s' "$value"
}
SSH_USER="$(setting SSH_USER)"
DEPLOYMENT_HOST="$(setting DEPLOYMENT_HOST)"
REMOTE_DIR="$(setting REMOTE_DIR)"
REMOTE_DIR="${REMOTE_DIR:-lister}"
if [[ -z "$SSH_USER" || -z "$DEPLOYMENT_HOST" ]]; then
  echo "SSH_USER and DEPLOYMENT_HOST must be set in deploy.env." >&2
  exit 1
fi

read -rsp "New password for ${email}: " password; echo
read -rsp "Repeat it: " password2; echo
if [[ "$password" != "$password2" ]]; then
  echo "The passwords don't match." >&2
  exit 1
fi
if (( ${#password} < 8 )); then
  echo "The password must be at least 8 characters." >&2
  exit 1
fi

printf '%s\n' "$password" | ssh "${SSH_USER}@${DEPLOYMENT_HOST}" \
  "cd ~/${REMOTE_DIR} && docker compose exec -T app lister-backend set-password $(printf '%q' "$email")"
