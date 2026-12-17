#!/usr/bin/env bash
# Checks the Git conventions described in CONTRIBUTING.md.
#
#   conventions.sh title "<PR title>"           PR title (Conventional Commits header)
#   conventions.sh commit-msg <file>            commit message file (git commit-msg hook)
#   conventions.sh commits <base> <head>        every non-merge commit in base..head (CI)
#   conventions.sh branch <head> <base>         branch name and merge target
#   conventions.sh pre-push <remote> [url]      commits about to be pushed (git pre-push hook)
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

err() { printf '%s\n' "$*" >&2; }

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

check_message() { # check_message <allow_wip> ; message on stdin
  local allow_wip=$1 msg header second
  msg=$(clean_message)
  header=$(printf '%s\n' "$msg" | sed -n 1p)
  second=$(printf '%s\n' "$msg" | sed -n 2p)

  case $header in
    'Merge '*) return 0 ;;                 # git merge (merge commits are not linted)
    'Revert "'*'"') return 0 ;;            # git revert's own header
    'fixup! '* | 'squash! '* | 'amend! '*)
      if [ "$allow_wip" = 1 ]; then return 0; fi
      err "squash '$header' into its commit before pushing (git rebase -i --autosquash)"
      return 1 ;;
  esac

  check_header "$header" "Commit header" || return 1
  if [ -n "$second" ]; then
    err "Leave a blank line between the header and the body: '$header'"
    return 1
  fi
}

check_commits() { # check_commits <git rev-list arguments...>
  local sha bad=0
  for sha in $(git rev-list --no-merges --reverse "$@"); do
    if ! git log -1 --format=%B "$sha" | check_message 0; then
      err "  in commit $(git log -1 --format='%h %s' "$sha")"
      bad=1
    fi
  done
  return $bad
}

check_branch_name() { # check_branch_name <branch>
  local name=$1
  case $name in dependabot/*) return 0 ;; esac
  if ! [[ $name =~ ^($BRANCH_PREFIXES)/$SLUG_RE$ ]]; then
    err "Branch '$name' must be named <type>/<short-name> in lowercase."
    err "  types: ${BRANCH_PREFIXES//|/, }"
    err "  example: feat/zip-list, fix/pty-spawn, release/1.2.0"
    return 1
  fi
}

# git pre-push hook: stdin has "<local ref> <local sha> <remote ref> <remote sha>" per ref.
# Checks the commits the remote does not have yet, as CI will, plus the branch name.
# master, dev and tags are skipped: syncing a fork is fine, and the server's rules guard them.
check_pre_push() { # check_pre_push <remote name>
  local remote=$1 lref lsha rref rsha branch bad=0
  local zero=0000000000000000000000000000000000000000
  while read -r lref lsha rref rsha; do
    [ -n "${lref:-}" ] || continue
    [ "$lsha" = "$zero" ] && continue          # deleting a remote branch
    case $rref in
      refs/heads/master | refs/heads/dev | refs/tags/*) continue ;;
      refs/heads/*) branch=${rref#refs/heads/} ;;
      *) continue ;;
    esac

    check_branch_name "$branch" || bad=1
    if [ "$rsha" != "$zero" ] && git cat-file -e "$rsha^{commit}" 2>/dev/null; then
      check_commits "$rsha..$lsha" || bad=1
    else                                      # new branch: what no remote branch has
      check_commits "$lsha" --not --remotes="$remote" || bad=1
    fi
  done
  if [ $bad -ne 0 ]; then
    err "Push stopped. Fix the commits above (git commit --amend, git rebase -i), or skip once with --no-verify."
  fi
  return $bad
}

check_branch() { # check_branch <head> <base>
  local head=$1 base=$2
  case $head in
    master) err "Do not open a PR from 'master'."; return 1 ;;
    dev)
      [ "$base" = master ] && return 0
      err "'dev' is merged only into 'master'."; return 1 ;;
  esac

  check_branch_name "$head" || return 1

  if [ "$base" = master ]; then
    case $head in
      hotfix/* | release/*) return 0 ;;
      *) err "Only dev, hotfix/* and release/* merge into 'master'; open '$head' against 'dev'."
         return 1 ;;
    esac
  fi
}

cmd=${1:-}
case $cmd in
  title)      [ $# -eq 2 ] || { err "usage: $0 title <title>"; exit 2; }
              check_header "$2" "PR title" ;;
  commit-msg) [ $# -eq 2 ] || { err "usage: $0 commit-msg <file>"; exit 2; }
              check_message 1 <"$2" ;;
  commits)    [ $# -eq 3 ] || { err "usage: $0 commits <base> <head>"; exit 2; }
              check_commits "$2..$3" ;;
  branch)     [ $# -eq 3 ] || { err "usage: $0 branch <head> <base>"; exit 2; }
              check_branch "$2" "$3" ;;
  pre-push)   [ $# -ge 2 ] || { err "usage: $0 pre-push <remote> [url] < refs"; exit 2; }
              check_pre_push "$2" ;;
  *)          err "usage: $0 {title|commit-msg|commits|branch|pre-push} ..."; exit 2 ;;
esac
