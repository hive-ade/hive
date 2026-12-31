#!/usr/bin/env bash
# Hive's Homebrew cask (TODO 39.3, D18.8), for `brew install --cask hive-ade/tap/hive`:
#   homebrew-cask.sh cask <version> <sha256 of the .dmg>
#       Prints the cask of a published release: the universal .dmg, for both architectures.
#   homebrew-cask.sh push <tap repository> <cask file>
#       Commits the file as Casks/hive.rb in the tap, which may still be empty, and pushes it. Does
#       nothing when the tap already has it, and refuses an older version than the tap's (the
#       release run of an old tag, run again). $HOMEBREW_TAP_TOKEN is GitHub's token for it: git
#       asks a credential helper that reads it from the environment, so it is in no URL, argument,
#       file or log.
set -euo pipefail

die() { echo "homebrew-cask: $*" >&2; exit 1; }
root=$(cd "$(dirname "$0")/.." && pwd)

# The oldest macOS the app runs on (its LSMinimumSystemVersion), by Homebrew's name.
minimum_macos() {
  local version
  version=$(jq -er .bundle.macOS.minimumSystemVersion "$root/src-tauri/tauri.release.macos.conf.json")
  case $version in
    12.0) echo monterey ;;
    13.0) echo ventura ;;
    14.0) echo sonoma ;;
    15.0) echo sequoia ;;
    26.0) echo tahoe ;;
    *) die "Homebrew's name of macOS $version is not known here: add it" ;;
  esac
}

# `zap` lists what crates/hive/src/uninstall.rs removes, name by name, so nothing else in ~/.hive
# goes (scripts/test-scripts.sh compares the two). Left out, as only the app can ask or tidy up:
#   accounts   the Claude accounts' folders, which uninstalling keeps unless asked
#   archives   the archived worktrees: the user's work, with refs in their repositories
#   ~/.local/bin/hive, ~/.local/share/hive and ~/.config/hive, whose names another tool may use
#
# There is no `uninstall quit:`: Homebrew would send it, again and again for 10 s, on every `brew
# upgrade` too, and Hive takes a second request to quit within 5 s as "quit now" (`quit_decision`,
# src-tauri/src/lib.rs): working agents would end and unsaved edits be lost. So a running Hive has its
# app replaced on disk, and the new version runs from its next start. Until then (read in the source):
#   - its service, terminals and agents go on: they run from ~/.hive/bin, which is written only when
#     the app connects to the service;
#   - connecting again after the service ended starts the new version's service, which refuses the old
#     app ("The app and the Hive service versions differ"); restarting Hive fixes it;
#   - a remote host that still needs this app's `hive` is sent the new version's, which the host
#     refuses by its version, changing nothing; it installs once Hive restarted;
#   - TypeScript's server, if not installed yet, may not be found in the app: Hive offers its download;
#   - the update check offers the version already on disk, and "Restart to update" installs it again;
#     an older one downloaded before replaces it when Hive quits, until the next check.
cask() {
  local version=$1 sha256=$2 macos
  [[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "not a version: $version"
  [[ $sha256 =~ ^[0-9a-f]{64}$ ]] || die "not a SHA-256: $sha256"
  macos=$(minimum_macos)
  cat <<CASK
# Written by hive-ade/hive's release workflow (scripts/homebrew-cask.sh): change it there.
cask "hive" do
  version "$version"
  sha256 "$sha256"

  url "https://github.com/hive-ade/hive/releases/download/v#{version}/Hive_#{version}_universal.dmg"
  name "Hive"
  desc "Companion for Claude Code agents: terminals, worktrees and review"
  homepage "https://github.com/hive-ade/hive"

  auto_updates true
  depends_on macos: :$macos

  app "Hive.app"

  zap trash: [
        "~/.hive/bin",
        "~/.hive/cache",
        "~/.hive/comments.json",
        "~/.hive/hive-hooks.json",
        "~/.hive/mentions.json",
        "~/.hive/notes.json",
        "~/.hive/offered-pulls.json",
        "~/.hive/open-sessions.json",
        "~/.hive/plain.git",
        "~/.hive/plugin-list.json",
        "~/.hive/plugins",
        "~/.hive/plugins-data",
        "~/.hive/ports.json",
        "~/.hive/projects.json",
        "~/.hive/provenance",
        "~/.hive/radar",
        "~/.hive/reminders.json",
        "~/.hive/reviews.json",
        "~/.hive/seen",
        "~/.hive/seen.json",
        "~/.hive/servers",
        "~/.hive/settings.json",
        "~/.hive/settings.new",
        "~/.hive/shared",
        "~/.hive/sharing.json",
        "~/.hive/shell",
        "~/.hive/silences.json",
        "~/.hive/snapshots",
        "~/.hive/spaces.json",
        "~/.hive/themes",
        "~/.hive/usage-history.json",
        "~/.hive/usage.json",
        "~/Library/Application Support/com.lucas.hive",
        "~/Library/Caches/com.lucas.hive",
        "~/Library/Logs/Hive",
        "~/Library/Preferences/com.lucas.hive.plist",
        "~/Library/WebKit/com.lucas.hive",
      ],
      rmdir: "~/.hive"

  caveats <<~EOS
    Hive is not notarized by Apple, so macOS 15 and later block its first opening. Open Hive
    once and click Done, then go to System Settings, Privacy & Security, and click Open Anyway
    next to the message about Hive. Later openings and updates need nothing: Hive updates itself.

    Homebrew does not quit Hive, so that no agent ends: after a brew upgrade, restart Hive when
    it suits you, and quit it yourself before a brew uninstall.

    brew uninstall --zap keeps ~/.hive/accounts and ~/.hive/archives, your Claude accounts and
    archived worktrees. To remove those too, use Hive > Uninstall Hive... instead.
  EOS
end
CASK
}

# version_of <cask file>
version_of() { sed -n 's/^  version "\([0-9.]*\)"$/\1/p' "$1"; }

push() {
  local repository=$1 file=$2 new old
  [ -f "$file" ] || die "no such file: $file"
  new=$(version_of "$file")
  [ -n "$new" ] || die "no version in $file"
  work=$(mktemp -d)
  trap 'rm -rf "$work"' EXIT
  local tap=$work/tap
  # The first, empty helper drops the machine's own. The second holds the variable's name, not its
  # value, and git runs it only when the server asks.
  # shellcheck disable=SC2016
  local git=(git -c credential.helper=
    -c 'credential.helper=!f() { echo username=x-access-token; echo "password=$HOMEBREW_TAP_TOKEN"; }; f')
  export GIT_TERMINAL_PROMPT=0
  "${git[@]}" clone --quiet --depth 1 "$repository" "$tap"
  mkdir -p "$tap/Casks"
  if [ -f "$tap/Casks/hive.rb" ]; then
    old=$(version_of "$tap/Casks/hive.rb")
    [ "$(printf '%s\n' "$old" "$new" | sort -V | tail -1)" = "$new" ] ||
      die "the tap has Hive $old, newer than $new: left as it is"
  fi
  cp "$file" "$tap/Casks/hive.rb"
  git -C "$tap" add Casks/hive.rb
  if git -C "$tap" diff --cached --quiet; then
    echo "the tap already has this cask of Hive $new"
    return
  fi
  git -C "$tap" -c user.name="github-actions[bot]" \
    -c user.email="41898282+github-actions[bot]@users.noreply.github.com" \
    commit --quiet -m "hive $new"
  "${git[@]}" -C "$tap" push --quiet origin HEAD
  echo "the tap has Hive $new"
}

case ${1:-} in
  cask) [ $# = 3 ] || die "usage: $0 cask <version> <sha256>"; cask "$2" "$3" ;;
  push) [ $# = 3 ] || die "usage: $0 push <tap repository> <cask file>"; push "$2" "$3" ;;
  *) die "usage: $0 cask <version> <sha256> | push <tap repository> <cask file>" ;;
esac
