#!/usr/bin/env bash
# Tests for scripts/conventions.sh. Run: scripts/conventions_test.sh
set -u

here=$(cd "$(dirname "$0")" && pwd)
check="$here/conventions.sh"
failures=0
count=0

expect() { # expect <0|1> <description> <command...>
  local want=$1 desc=$2
  shift 2
  count=$((count + 1))
  "$@" >/dev/null 2>&1
  local got=$?
  [ "$got" -ne 0 ] && got=1
  if [ "$got" -ne "$want" ]; then
    failures=$((failures + 1))
    echo "FAIL: $desc (want exit $want, got $got)"
  fi
}

ok()  { expect 0 "$@"; }
bad() { expect 1 "$@"; }

# --- PR title / commit header ------------------------------------------------
ok  "plain type"               "$check" title "feat: add ZIP listing"
ok  "type with scope"          "$check" title "fix(pty): stop child dying before exec"
ok  "Korean description"       "$check" title "feat(search): Spotlight 기반 파일 찾기(⌘K) 추가"
ok  "breaking change marker"   "$check" title "refactor(core)!: drop the legacy viewer"
ok  "scope with dash and dot"  "$check" title "build(deps.cargo-lock): bump objc2"
ok  "every allowed type"       sh -c 'for t in feat fix docs style refactor perf test build ci chore revert; do "$0" title "$t: x" || exit 1; done' "$check"
bad "unknown type"             "$check" title "feature: add ZIP listing"
bad "uppercase type"           "$check" title "Feat: add ZIP listing"
bad "missing colon"            "$check" title "feat add ZIP listing"
bad "missing space after colon" "$check" title "feat:add ZIP listing"
bad "empty description"        "$check" title "feat: "
bad "double space"             "$check" title "feat:  add"
bad "empty scope"              "$check" title "feat(): add"
bad "uppercase scope"          "$check" title "feat(SSH): add"
bad "trailing period"          "$check" title "feat: add ZIP listing."
bad "no type at all"           "$check" title "macOS 앱에 접힘 아이콘 적용"
bad "over 100 characters"      "$check" title "feat: $(printf 'a%.0s' $(seq 1 95))"
ok  "100 characters exactly"   "$check" title "feat: $(printf 'a%.0s' $(seq 1 94))"
ok  "100 Korean chars counts characters, not bytes" \
                               "$check" title "feat: $(printf '가%.0s' $(seq 1 94))"
bad "Revert header is not a PR title" "$check" title 'Revert "feat: add ZIP listing"'

# --- commit message (local hook) -------------------------------------------
msg=$(mktemp)
trap 'rm -f "$msg"; rm -rf "${repo:-}" "${remote:-}"' EXIT
printf 'feat: add ZIP listing\n\nBody text.\n' >"$msg"
ok  "hook: valid message with body"   "$check" commit-msg "$msg"
printf '# Please enter the commit message\nfix: hash in background\n' >"$msg"
ok  "hook: skips git comment lines"   "$check" commit-msg "$msg"
printf 'Merge branch '\''dev'\'' into feat/x\n' >"$msg"
ok  "hook: allows merge commits"      "$check" commit-msg "$msg"
printf 'Revert "feat: add ZIP listing"\n\nThis reverts commit abc.\n' >"$msg"
ok  "hook: allows git revert header"  "$check" commit-msg "$msg"
printf 'fixup! feat: add ZIP listing\n' >"$msg"
ok  "hook: allows fixup! while working" "$check" commit-msg "$msg"
printf 'wip\n' >"$msg"
bad "hook: rejects free text"         "$check" commit-msg "$msg"
printf 'feat: add\nsecond line glued to header\n' >"$msg"
bad "hook: body must follow a blank line" "$check" commit-msg "$msg"

# --- branch name and merge target ------------------------------------------
ok  "feat branch into dev"       "$check" branch feat/zip-list dev
ok  "feature alias into dev"     "$check" branch feature/hwp dev
ok  "fix branch into dev"        "$check" branch fix/pty-spawn dev
ok  "ci branch into dev"         "$check" branch ci/git-conventions dev
ok  "dependabot into dev"        "$check" branch dependabot/cargo/objc2-0.6 dev
ok  "dev into master (release)"    "$check" branch dev master
ok  "hotfix into master"           "$check" branch hotfix/crash-on-open master
ok  "release into master"          "$check" branch release/1.2.0 master
ok  "hotfix back into dev"       "$check" branch hotfix/crash-on-open dev
bad "feature straight into master" "$check" branch feat/zip-list master
bad "unknown prefix"             "$check" branch limitKim/icon-refinement-4 dev
bad "no prefix"                  "$check" branch ci dev
bad "uppercase slug"             "$check" branch feat/ZipList dev
bad "nested slug"                "$check" branch feat/a/b dev
bad "empty slug"                 "$check" branch feat/ dev
bad "master into dev"              "$check" branch master dev
bad "dev into dev"               "$check" branch dev dev

# --- commits in a PR range (CI) --------------------------------------------
repo=$(mktemp -d)
git -C "$repo" init -q -b master
git -C "$repo" -c user.name=t -c user.email=t@t commit -q --allow-empty -m "chore: start"
base=$(git -C "$repo" rev-parse HEAD)
git -C "$repo" checkout -q -b feat/x
git -C "$repo" -c user.name=t -c user.email=t@t commit -q --allow-empty -m "test: add failing case"
git -C "$repo" -c user.name=t -c user.email=t@t commit -q --allow-empty -m "feat: make it pass"
good_head=$(git -C "$repo" rev-parse HEAD)
git -C "$repo" checkout -q master
git -C "$repo" -c user.name=t -c user.email=t@t commit -q --allow-empty -m "docs: unrelated"
git -C "$repo" checkout -q feat/x
git -C "$repo" -c user.name=t -c user.email=t@t merge -q --no-ff --no-edit master
merged_head=$(git -C "$repo" rev-parse HEAD)
git -C "$repo" -c user.name=t -c user.email=t@t commit -q --allow-empty -m "fixup! feat: make it pass"
fixup_head=$(git -C "$repo" rev-parse HEAD)
git -C "$repo" -c user.name=t -c user.email=t@t commit -q --allow-empty -m "update stuff"
bad_head=$(git -C "$repo" rev-parse HEAD)

ok  "range: all conventional"            sh -c 'cd "$0" && "$1" commits "$2" "$3"' "$repo" "$check" "$base" "$good_head"
ok  "range: merge commits are skipped"   sh -c 'cd "$0" && "$1" commits "$2" "$3"' "$repo" "$check" "$base" "$merged_head"
bad "range: fixup! must be squashed before merge" \
                                         sh -c 'cd "$0" && "$1" commits "$2" "$3"' "$repo" "$check" "$merged_head" "$fixup_head"
bad "range: one bad commit fails"        sh -c 'cd "$0" && "$1" commits "$2" "$3"' "$repo" "$check" "$base" "$bad_head"

# --- pre-push (local hook) ---------------------------------------------------
# stdin lines: <local ref> <local sha> <remote ref> <remote sha>
zero=0000000000000000000000000000000000000000
remote=$(mktemp -d)
git init -q --bare "$remote"
git -C "$repo" remote add origin "$remote"
git -C "$repo" push -q origin "$base:refs/heads/master"
git -C "$repo" fetch -q origin

push() { # push <stdin line> ; runs the hook in $repo
  printf '%s\n' "$1" | (cd "$repo" && "$check" pre-push origin)
}

ok  "pre-push: new branch with conventional commits" push "refs/heads/feat/x $good_head refs/heads/feat/x $zero"
bad "pre-push: new branch with a bad commit"         push "refs/heads/feat/x $bad_head refs/heads/feat/x $zero"
bad "pre-push: fixup! must be squashed before push"  push "refs/heads/feat/x $fixup_head refs/heads/feat/x $zero"
bad "pre-push: badly named branch"                   push "refs/heads/wip $good_head refs/heads/wip $zero"
ok  "pre-push: only commits the remote lacks"        push "refs/heads/feat/x $good_head refs/heads/feat/x $base"
ok  "pre-push: merge commits are skipped"            push "refs/heads/feat/x $merged_head refs/heads/feat/x $good_head"
ok  "pre-push: deleting a branch"                    push "(delete) $zero refs/heads/feat/x $good_head"
ok  "pre-push: syncing master is not checked"          push "refs/heads/master $bad_head refs/heads/master $base"
ok  "pre-push: tags are not checked"                 push "refs/tags/v1.0.0 $bad_head refs/tags/v1.0.0 $zero"
ok  "pre-push: nothing to push"                      push ""

# --- usage -------------------------------------------------------------------
bad "unknown subcommand"                 "$check" nope

echo "$((count - failures))/$count passed"
[ "$failures" -eq 0 ]
