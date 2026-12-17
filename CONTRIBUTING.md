# 기여 규칙: 브랜치, 커밋, PR

이 레포의 Git 규칙입니다. PR을 열면 CI(`.github/workflows/conventions.yml`)가 PR 제목, 커밋 메시지, 브랜치 이름을 검사합니다. 검사 규칙은 모두 `scripts/conventions.sh` 한 파일에 있습니다.

| 영역 | 기준으로 삼은 표준 |
| --- | --- |
| 커밋 메시지, PR 제목 | [Conventional Commits 1.0.0](https://www.conventionalcommits.org/ko/v1.0.0/). 타입 목록은 [Angular 규칙](https://github.com/angular/angular/blob/main/CONTRIBUTING.md#type)과 [commitlint config-conventional](https://github.com/conventional-changelog/commitlint/tree/master/%40commitlint/config-conventional)을 따릅니다 |
| 브랜치 | [Git Flow](https://nvie.com/posts/a-successful-git-branching-model/)를 줄인 `dev` + `master` 구조입니다. 이름은 [Conventional Branch](https://conventional-branch.github.io/)를 따릅니다 |
| 버전 | [Semantic Versioning 2.0.0](https://semver.org/lang/ko/). 커밋 타입으로 다음 버전을 정합니다 |

## 브랜치

```
feat/*, fix/*, … ──PR──▶ dev ──PR(배포)──▶ master ──태그 vX.Y.Z
                          ▲                  │
                          └──── hotfix/* ◀───┘
```

| 브랜치 | 역할 | 어디서 만드나 | 어디로 PR하나 |
| --- | --- | --- | --- |
| `master` | 배포한 코드. 커밋마다 배포할 수 있는 상태 | — | — |
| `dev` | 다음 배포에 들어갈 기능을 모으는 곳. **기본 브랜치** | `master` | `master` |
| `<type>/<이름>` | 작업 하나 | 최신 `origin/dev` | `dev` |
| `release/<버전>` | 배포 전 마지막 정리가 필요할 때만 | `dev` | `master`, 이후 `dev`에도 |
| `hotfix/<이름>` | 배포한 버전의 급한 수정 | `master` | `master`, 이후 `dev`에도 |

- **이름 형식:** `<type>/<짧은-이름>`. 소문자, 숫자, `-`, `.`만 씁니다. 슬래시는 하나만 씁니다.
  - type: `feat`, `fix`, `docs`, `style`, `refactor`, `perf`, `test`, `build`, `ci`, `chore`, `revert`. 커밋 타입과 같습니다.
  - Git Flow 이름인 `feature`, `bugfix`, `hotfix`, `release`도 씁니다.
  - 예: `feat/zip-list`, `fix/pty-spawn`, `docs/contributing`, `release/1.2.0`
  - 예외: `dependabot/…`은 검사하지 않습니다.
- **`master` 쪽으로는** `dev`, `hotfix/*`, `release/*`만 PR합니다. 작업 브랜치는 `dev`로 PR합니다.
- **한 브랜치에는 작업 하나만** 넣습니다. PR 위에 PR을 쌓지 않습니다.
- **직접 푸시 금지:** `dev`와 `master`에는 직접 커밋하거나 푸시하지 않습니다.

## 커밋 메시지

```
<type>(<scope>)!: <설명>

<본문: 무엇을, 왜 바꿨는지>

<꼬리말: BREAKING CHANGE: …, Refs #12 등>
```

- **type** (필수):

  | type | 언제 | SemVer |
  | --- | --- | --- |
  | `feat` | 사용자가 쓸 수 있는 기능 추가 | MINOR |
  | `fix` | 버그 수정 | PATCH |
  | `perf` | 성능 개선 | PATCH |
  | `refactor` | 동작은 그대로, 구조만 변경 | — |
  | `test` | 테스트 추가·수정 | — |
  | `docs` | 문서만 | — |
  | `style` | 포맷, 공백 등 의미 없는 변경 | — |
  | `build` | 빌드, 패키징, 의존성 (`Cargo.toml`, `Makefile`, `packaging/`) | — |
  | `ci` | CI 설정 (`.github/`) | — |
  | `chore` | 그 밖의 잡일 | — |
  | `revert` | 이전 커밋 되돌리기 | — |

- **scope** (선택): 바뀐 영역입니다. 소문자로 씁니다. 예: `ssh`, `pty`, `search`, `preview`, `hex`, `core`.
- **`!`** (선택): 호환되지 않는 변경입니다. 꼬리말에 `BREAKING CHANGE: <설명>`을 함께 쓰면 MAJOR가 올라갑니다.
- **설명:** 한국어와 영어 모두 됩니다. 마침표로 끝내지 않습니다. 헤더 전체는 100자 이내입니다. 문자 수로 세므로 한글도 한 글자가 1자입니다.
- **본문:** 헤더 다음에 빈 줄을 하나 두고 씁니다.
- **커밋 하나에는 논리적 변경 하나만** 넣습니다. TDD로 `test:` 커밋과 `feat:` 커밋을 나누는 것을 권장합니다.
- **CI에서 거르지 않는 것:** git이 만든 `Merge …` 커밋과 `Revert "…"` 커밋입니다.
- **푸시 전에 정리할 것:** `fixup!`, `squash!` 커밋은 로컬에서는 허용됩니다. 푸시한 브랜치는 rebase하지 않으므로, **푸시 전에** `git rebase -i --autosquash`로 합칩니다. 합치지 않으면 pre-push 훅과 CI에서 막힙니다.

```
feat(search): Spotlight 기반 파일 찾기(⌘K) 추가
fix(pty): stop the child from exiting before the shell starts
refactor(core)!: 미리보기 API를 비동기로 변경

BREAKING CHANGE: Preview::load가 이제 콜백을 받습니다.
```

### 로컬 훅

CI에서 실패하기 전에 내 컴퓨터에서 먼저 잡으려면 클론한 뒤 한 번 실행하세요.

```sh
make hooks   # git config core.hooksPath .githooks
```

| 훅 | 언제 | 무엇을 |
| --- | --- | --- |
| `commit-msg` | 커밋할 때마다 | 메시지 형식을 검사합니다. `fixup!`은 허용합니다 |
| `pre-push` | 푸시할 때 | 원격에 아직 없는 커밋을 CI와 같은 기준으로 검사하고, 브랜치 이름도 봅니다. `fixup!`은 막습니다. `master`, `dev`, 태그는 건너뜁니다. fork의 master를 원본과 맞출 때 막히지 않게 하려는 것이고, 직접 푸시는 서버의 브랜치 보호가 막습니다 |

- **훅을 한 번 건너뛰려면:** `--no-verify`를 붙이세요. CI는 같은 검사를 다시 합니다.
- **훅을 켜기 전에 만든 커밋:** pre-push가 잡아냅니다. 다른 도구로 만든 커밋도 마찬가지입니다.

## PR

- **제목:** 커밋 헤더와 같은 형식입니다. 예: `feat(ssh): SSH 접속 관리와 SFTP 사이드바 추가`
  - merge 커밋에는 PR 제목이 남으니, PR 전체를 한 줄로 요약해 쓰세요.
  - 제목은 언제든 고칠 수 있고, 고치면 검사가 다시 돕니다.
- **본문:** `.github/pull_request_template.md` 양식을 따릅니다. 관련 이슈는 `Closes #N`으로 연결합니다.
- **머지 방식:** merge 커밋(`--no-ff`)입니다.
  - 커밋마다 규칙을 검사하므로, 각 커밋이 그대로 기록에 남습니다.
  - PR 하나는 merge 커밋 하나로 묶이므로 통째로 되돌릴 수 있습니다: `git revert -m 1 <merge 커밋>`
  - 작업 브랜치를 최신 `dev`에 맞출 때는 `git merge origin/dev`를 씁니다. 푸시한 브랜치는 rebase나 force-push를 하지 않습니다.

## 배포와 버전

1. `dev` → `master` PR을 엽니다. 제목 예: `chore(release): v1.2.0`
2. 머지한 뒤 `master`에 `vX.Y.Z` 태그를 붙입니다. 버전은 지난 태그 이후의 커밋으로 정합니다.
   - `BREAKING CHANGE`나 `!`가 있으면 MAJOR를 올립니다.
   - `feat`가 있으면 MINOR를 올립니다.
   - 그 밖에는 PATCH를 올립니다.
3. `hotfix/*`를 `master`에 머지했으면 `master`를 `dev`에도 머지합니다.

## 저장소 설정 (관리자)

규칙을 강제하려면 GitHub 설정이 필요합니다.

1. **기본 브랜치:** Settings → General → Default branch를 `dev`로 바꿉니다.
   - 그래야 새 PR이 자동으로 `dev`를 향합니다.
   - `Closes #N`도 `dev`에 머지될 때 이슈를 닫습니다.
2. **머지 방식:** Settings → General → Pull Requests에서 **Allow merge commits**만 켭니다.
3. **브랜치 보호:** Settings → Rules → Rulesets에서 `master`와 `dev`에 다음을 켭니다.
   - Require a pull request before merging
   - Require status checks to pass: `PR title`, `Branch name`, `Commit messages`, `Convention checker tests`
   - Block force pushes
4. **기존 PR:** 지금 `master`를 향하는 PR은 대상 브랜치를 `dev`로 바꿉니다.
