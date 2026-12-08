//! The stand-ins a device's home has for the installers' programs (`super`), and for a Claude
//! Code of the person's.

/// Claude Code's installer as a stand-in, run in the home it's given: puts a `claude` printing
/// the version it's given among its versions, and links it in place, as the real one does.
pub const CLAUDE_INSTALLER: &str = r#"version="$1"
/bin/mkdir -p "$HOME/.local/bin" "$HOME/.local/share/claude/versions"
at="$HOME/.local/share/claude/versions/$version"
printf '#!/bin/sh\necho "%s (Claude Code)"\n' "$version" > "$at"
/bin/chmod 755 "$at"
/bin/ln -sfn "$at" "$HOME/.local/bin/claude"
"#;

/// `OpenCode`'s installer as a stand-in, given `--version <version>`: puts an `opencode` printing
/// it where the real one does.
pub const OPENCODE_INSTALLER: &str = r#"version="$2"
/bin/mkdir -p "$HOME/.opencode/bin"
printf '#!/bin/sh\necho "%s"\n' "$version" > "$HOME/.opencode/bin/opencode.$$"
/bin/chmod 755 "$HOME/.opencode/bin/opencode.$$"
/bin/mv "$HOME/.opencode/bin/opencode.$$" "$HOME/.opencode/bin/opencode"
"#;

/// A stand-in for `curl -fsSL <url>` of the device whose home is `{home}`: says what it was
/// asked, then prints the installer of that URL.
pub const CURL: &str = r#"echo "$*" >> '{home}/curl.log'
case "$2" in
  *claude.ai*) /bin/cat '{home}/claude-install.sh' ;;
  *opencode.ai*) /bin/cat '{home}/opencode-install.sh' ;;
esac"#;

/// A stand-in for `bash -s <arguments>`: says what it was asked and in which home, fails while
/// the device's `fails` counts down, then runs what it's given with the arguments.
pub const BASH: &str = r#"echo "$* HOME=$HOME" >> '{home}/bash.log'
if [ -s '{home}/fails' ]; then
  left=$(/bin/cat '{home}/fails')
  echo $((left - 1)) > '{home}/fails'
  if [ "$left" -gt 0 ]; then
    echo "Downloading..."
    echo "error: the download failed" >&2
    exit 1
  fi
fi
exec /bin/sh "$@""#;

/// A stand-in for `bash -s <arguments>` that holds every install until the device's `go` is
/// there, and says when it ended.
pub const HELD_BASH: &str = r#"echo "$* HOME=$HOME" >> '{home}/bash.log'
while [ ! -e '{home}/go' ]; do /bin/sleep 0.05; done
/bin/sh "$@"
ended=$?
echo ended >> '{home}/bash.log'
exit $ended"#;

/// A Claude Code of the person's on a host, which says it ran.
pub const PERSONS_CLAUDE: &str = r"echo ran >> '{home}/persons.log'
echo '2.0.0 (Claude Code)'";
