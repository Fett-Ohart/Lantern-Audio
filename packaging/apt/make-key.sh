#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Lantern Audio contributors
# Make the key Lantern's package source is signed with, on the owner's own
# computer. Run once. Two files come out:
#   lantern.asc          the public half, for packaging/apt/ in the repository
#   lantern-private.asc  the private half, only for GitHub's secrets
# Whoever has the private half can send programs to everyone who uses the
# source: it never goes into a chat, a mail or a repository.
#
#   sh packaging/apt/make-key.sh <folder>
set -eu
umask 077
dir=$1
mkdir -p "$dir"
[ ! -e "$dir/lantern-private.asc" ] || { echo "There's a key in $dir already; nothing changed." >&2; exit 1; }
GNUPGHOME=$(mktemp -d)
export GNUPGHOME
trap 'gpgconf --kill gpg-agent 2>/dev/null || true; rm -rf "$GNUPGHOME"' EXIT
gpg --batch --quiet --passphrase '' --quick-generate-key "Lantern package source" rsa4096 sign never
gpg --batch --armor --export > "$dir/lantern.asc"
gpg --batch --armor --export-secret-keys > "$dir/lantern-private.asc"
echo "Made lantern.asc (public) and lantern-private.asc (keep it secret) in $dir."
