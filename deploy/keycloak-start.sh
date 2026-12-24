#!/bin/bash
# Refuses to start with anything left empty, so there is never a sign-in server with a default password.
set -eu
for v in KC_DB_PASSWORD KC_BOOTSTRAP_ADMIN_USERNAME KC_BOOTSTRAP_ADMIN_PASSWORD KEYSTEAD_CLIENT_SECRET KC_HOSTNAME; do
  [ -n "${!v}" ] || { echo "Set the KEYCLOAK_… values in .env ($v is empty). See docs/SELF-HOSTING.md." >&2; exit 1; }
done
# The realm is imported once; what you change afterwards stays.
exec /opt/keycloak/bin/kc.sh start --import-realm
