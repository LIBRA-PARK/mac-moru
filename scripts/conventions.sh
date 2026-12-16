#!/usr/bin/env bash
# Checks the Git conventions described in CONTRIBUTING.md.
#
#   conventions.sh title "<PR title>"           PR title (Conventional Commits header)
#   conventions.sh commit-msg <file>            commit message file (git commit-msg hook)
#   conventions.sh commits <base> <head>        every non-merge commit in base..head (CI)
#   conventions.sh branch <head> <base>         branch name and merge target
#   conventions.sh pre-push <remote> [url]      commits about to be pushed (git pre-push hook)
#
# Every failure says what is wrong and, on "fix:" lines, the commands that fix it.
# CI sets PR_NUMBER so those commands name the pull request.
#
# Works with macOS's bash 3.2 and with Linux; needs only git.
set -u
export LC_ALL=C # match bytes; lengths are counted as UTF-8 characters below

TYPES='feat|fix|docs|style|refactor|perf|test|build|ci|chore|revert'
HEADER_RE="^($TYPES)(\([a-z0-9][a-z0-9._/-]*\))?!?: [^ ].*$"
MAX_HEADER=100

# Branch prefixes: the commit types plus the Git Flow names people already use.
BRANCH_PREFIXES="$TYPES|feature|bugfix|hotfix|release"
SLUG_RE='[a-z0-9][a-z0-9._-]*'

PR=${PR_NUMBER:-<PR number>}
squash=0
NEW_HEADER='"<type>(<scope>): <description>"'

err() { printf '%s\n' "$*" >&2; }

fix() { # fix <line> [line...] : how to fix the failure just reported
  err "  fix:      $1"
  shift
  local line
  for line in "$@"; do err "            $line"; done
}

blocked() { err "The PR cannot be merged until this check passes. Rules: CONTRIBUTING.md"; }

suggest_branch() { # suggest_branch <bad name> : a valid name to rename it to
  local name prefix slug
  name=$(printf '%s' "$1" | tr 'A-Z' 'a-z')
  case $name in
    */*) prefix=${name%%/*}; slug=${name#*/} ;;
    *)   prefix=''; slug=$name ;;
  esac
  [[ $prefix =~ ^($BRANCH_PREFIXES)$ ]] || prefix='<type>'
  slug=$(printf '%s' "$slug" | tr -c 'a-z0-9._-' '-' | sed -e 's/^[^a-z0-9]*//')
  printf '%s/%s\n' "$prefix" "${slug:-<short-name>}"
}

# Characters, not bytes: drop UTF-8 continuation bytes before counting.
char_len() { printf '%s' "$1" | tr -d '\200-\277' | wc -c | tr -d ' '; }

check_header() { # check_header <header> <what>
  local h=$1 what=$2
  if ! [[ $h =~ $HEADER_RE ]]; then
    err "$what does not follow Conventional Commits: '$h'"
    err "  expected: <type>(<scope>)?!?: <description>"
    err "  types:    ${TYPES//|/, }"
    err "  example:  feat(search): Spotlight 기반 파일 찾기 추가"
    return 1
  fi
  if [[ $h == *. ]]; then
    err "$what must not end with a period: '$h'"
    return 1
  fi
  local n
  n=$(char_len "$h")
  if [ "$n" -gt "$MAX_HEADER" ]; then
    err "$what is $n characters; keep it to $MAX_HEADER: '$h'"
    return 1
  fi
}

# A commit message as git would record it: comments and leading blank lines dropped.
clean_message() { sed -e '/^#/d' | sed -e '/./,$!d'; }

check_message() { # check_message <allow_wip> ; message on stdin ; sets squash=1 for fixup!
  local allow_wip=$1 msg header second
  squash=0
  msg=$(clean_message)
  header=$(printf '%s\n' "$msg" | sed -n 1p)
  second=$(printf '%s\n' "$msg" | sed -n 2p)

  case $header in
    'Merge '*) return 0 ;;                 # git merge (merge commits are not linted)
    'Revert "'*'"') return 0 ;;            # git revert's own header
    'fixup! '* | 'squash! '* | 'amend! '*)
      if [ "$allow_wip" = 1 ]; then return 0; fi
      err "'$header' must be squashed into the commit it fixes before it is pushed."
      squash=1
      return 1 ;;
  esac

  check_header "$header" "Commit header" || return 1
  if [ -n "$second" ]; then
    err "Leave a blank line between the header and the body: '$header'"
    return 1
  fi
}

# check_commits <pushed|unpushed> <base> <tip> <git rev-list arguments...>
# base: the commit the branch starts from, for the rebase commands in the fix.
check_commits() {
  local state=$1 base=$2 tip=$3 sha bad=0
  shift 3
  base=$(git rev-parse --short "$base" 2>/dev/null || printf '%s' "$base")
  tip=$(git rev-parse "$tip" 2>/dev/null || printf '%s' "$tip")
  for sha in $(git rev-list --no-merges --reverse "$@"); do
    check_message 0 <<<"$(git log -1 --format=%B "$sha")" && continue  # not a pipe: keeps $squash
    bad=1
    err "  in commit $(git log -1 --format='%h %s' "$sha")"
    if [ "$squash" = 1 ]; then
      fix "Squash it, without opening an editor:" \
          "GIT_SEQUENCE_EDITOR=: git rebase -i --autosquash $base"
    elif [ "$sha" = "$tip" ]; then
      fix "Reword the last commit:" "git commit --amend -m $NEW_HEADER"
    else
      local short
      short=$(git rev-parse --short "$sha")
      fix "Reword it, without opening an editor:" \
          "GIT_SEQUENCE_EDITOR=\"sed -i.bak 's/^pick $short/edit $short/'\" git rebase -i $short^" \
          "git commit --amend -m $NEW_HEADER" \
          "git rebase --continue"
    fi
    if [ "$state" = pushed ]; then
      err "            Then: git push --force-with-lease"
      err "            The commit is already pushed and CONTRIBUTING.md forbids rewriting a pushed"
      err "            branch, so ask the maintainer before you force-push."
    fi
  done
  return $bad
}

# check_branch_name <branch> <pr <base>|push <remote>> : the fix differs for a PR and a push
check_branch_name() {
  local name=$1 where=$2 arg=$3 new
  case $name in dependabot/*) return 0 ;; esac
  [[ $name =~ ^($BRANCH_PREFIXES)/$SLUG_RE$ ]] && return 0
  new=$(suggest_branch "$name")
  err "Branch '$name' must be named <type>/<short-name> in lowercase."
  err "  types:    ${BRANCH_PREFIXES//|/, }"
  err "  example:  feat/zip-list, fix/pty-spawn, release/1.2.0"
  if [ "$where" = pr ]; then
    fix "A PR's branch cannot be renamed. Push it under a valid name, open a new PR, close this one:" \
        "git branch -m $name $new" \
        "git push -u origin $new" \
        "gh pr create --base $arg" \
        "gh pr close $PR"
  else
    fix "Rename the branch, then push it:" \
        "git branch -m $name $new" \
        "git push -u $arg $new"
  fi
  return 1
}

# git pre-push hook: stdin has "<local ref> <local sha> <remote ref> <remote sha>" per ref.
# Checks the commits the remote does not have yet, as CI will, plus the branch name.
# master, dev and tags are skipped: syncing a fork is fine, and the server's rules guard them.
check_pre_push() { # check_pre_push <remote name>
  local remote=$1 lref lsha rref rsha branch first bad=0
  local zero=0000000000000000000000000000000000000000
  while read -r lref lsha rref rsha; do
    [ -n "${lref:-}" ] || continue
    [ "$lsha" = "$zero" ] && continue          # deleting a remote branch
    case $rref in
      refs/heads/master | refs/heads/dev | refs/tags/*) continue ;;
      refs/heads/*) branch=${rref#refs/heads/} ;;
      *) continue ;;
    esac

    check_branch_name "$branch" push "$remote" || bad=1
    if [ "$rsha" != "$zero" ] && git cat-file -e "$rsha^{commit}" 2>/dev/null; then
      check_commits unpushed "$rsha" "$lsha" "$rsha..$lsha" || bad=1
    else                                      # new branch: what no remote branch has
      first=$(git rev-list --reverse "$lsha" --not --remotes="$remote" | sed -n 1p)
      check_commits unpushed "${first:-$lsha}^" "$lsha" "$lsha" --not --remotes="$remote" || bad=1
    fi
  done
  if [ $bad -ne 0 ]; then
    err "Push stopped. Nothing was pushed: apply the fixes above, then push again."
  fi
  return $bad
}

check_branch() { # check_branch <head> <base>
  local head=$1 base=$2
  case $head in
    master)
      err "Do not open a PR from 'master': it holds released code."
      fix "Move the work to a branch, open the PR from it, close this one:" \
          "git switch -c <type>/<short-name>" \
          "git push -u origin <type>/<short-name>" \
          "gh pr create --base dev" \
          "gh pr close $PR"
      return 1 ;;
    dev)
      [ "$base" = master ] && return 0
      err "'dev' is merged only into 'master'."
      fix "gh pr edit $PR --base master"
      return 1 ;;
  esac

  check_branch_name "$head" pr "$base" || return 1

  if [ "$base" = master ]; then
    case $head in
      hotfix/* | release/*) return 0 ;;
      *) err "Only dev, hotfix/* and release/* merge into 'master'; '$head' goes into 'dev'."
         fix "gh pr edit $PR --base dev" \
             "The checks run again by themselves once the base changes."
         return 1 ;;
    esac
  fi
}

cmd=${1:-}
case $cmd in
  title)      [ $# -eq 2 ] || { err "usage: $0 title <title>"; exit 2; }
              check_header "$2" "PR title" || {
                fix "gh pr edit $PR --title $NEW_HEADER" \
                    "The checks run again by themselves once the title changes."
                blocked; exit 1; } ;;
  commit-msg) [ $# -eq 2 ] || { err "usage: $0 commit-msg <file>"; exit 2; }
              check_message 1 <"$2" || {
                fix "The commit was not created. Commit again with a valid message:" \
                    "git commit -m $NEW_HEADER"
                exit 1; } ;;
  commits)    [ $# -eq 3 ] || { err "usage: $0 commits <base> <head>"; exit 2; }
              check_commits pushed "$2" "$3" "$2..$3" || { blocked; exit 1; } ;;
  branch)     [ $# -eq 3 ] || { err "usage: $0 branch <head> <base>"; exit 2; }
              check_branch "$2" "$3" || { blocked; exit 1; } ;;
  pre-push)   [ $# -ge 2 ] || { err "usage: $0 pre-push <remote> [url] < refs"; exit 2; }
              check_pre_push "$2" ;;
  *)          err "usage: $0 {title|commit-msg|commits|branch|pre-push} ..."; exit 2 ;;
esac
