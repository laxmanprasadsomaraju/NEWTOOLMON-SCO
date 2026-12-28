# Sourced by restore.sh and practice.sh. Opens a backup locked with BACKUP_KEY into a folder beside it, which goes again at the end.
# The private key has to be in the gpg keyring of whoever runs this; gpg asks for its password.
unlocked=""
unlock() { # file -> sets $unlocked to a folder
  unlocked=$(umask 077; mktemp -d "$(dirname "$1")/.open.XXXXXX")
  gpg --quiet --decrypt "$1" | tar -C "$unlocked" --no-same-owner -xf - || { rm -rf "$unlocked"; echo "$1 could not be opened. Is the private key here? Nothing was changed" >&2; exit 1; }
}
