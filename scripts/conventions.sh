#!/usr/bin/env bash
# Checks the Git conventions described in CONTRIBUTING.md.
#
#   conventions.sh title "<PR title>"           PR title (Conventional Commits header)
#   conventions.sh commit-msg <file>            commit message file (git commit-msg hook)
#   conventions.sh commits <base> <head>        every non-merge commit in base..head (CI)
#   conventions.sh branch <head> <base>         branch name and merge target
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
      err "squash '$header' into its commit before merging (git rebase -i --autosquash)"
      return 1 ;;
  esac

  check_header "$header" "Commit header" || return 1
  if [ -n "$second" ]; then
    err "Leave a blank line between the header and the body: '$header'"
    return 1
  fi
}

check_commits() { # check_commits <base> <head>
  local base=$1 head=$2 sha bad=0
  for sha in $(git rev-list --no-merges --reverse "$base..$head"); do
    if ! git log -1 --format=%B "$sha" | check_message 0; then
      err "  in commit $(git log -1 --format='%h %s' "$sha")"
      bad=1
    fi
  done
  return $bad
}

check_branch() { # check_branch <head> <base>
  local head=$1 base=$2
  case $head in
    main) err "Do not open a PR from 'main'."; return 1 ;;
    dev)
      [ "$base" = main ] && return 0
      err "'dev' is merged only into 'main'."; return 1 ;;
    dependabot/*) return 0 ;;
  esac

  if ! [[ $head =~ ^($BRANCH_PREFIXES)/$SLUG_RE$ ]]; then
    err "Branch '$head' must be named <type>/<short-name> in lowercase."
    err "  types: ${BRANCH_PREFIXES//|/, }"
    err "  example: feat/zip-list, fix/pty-spawn, release/1.2.0"
    return 1
  fi

  if [ "$base" = main ]; then
    case $head in
      hotfix/* | release/*) return 0 ;;
      *) err "Only dev, hotfix/* and release/* merge into 'main'; open '$head' against 'dev'."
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
              check_commits "$2" "$3" ;;
  branch)     [ $# -eq 3 ] || { err "usage: $0 branch <head> <base>"; exit 2; }
              check_branch "$2" "$3" ;;
  *)          err "usage: $0 {title|commit-msg|commits|branch} ..."; exit 2 ;;
esac
