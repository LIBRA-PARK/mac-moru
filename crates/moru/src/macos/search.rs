//! 파일 찾기의 입력 해석, 순위, 경로 자동완성. AppKit에 의존하지 않아 단위 테스트로 검증합니다.
//!
//! 이름 비교는 호출하는 쪽에서 미리 접어 둔(NFC 정규화 + 소문자) 문자열로 합니다.
use std::cmp::Reverse;
use std::fs;
use std::path::{Path, PathBuf};

/// 결과 목록에 보여 줄 최대 개수.
pub(super) const MAX_RESULTS: usize = 50;

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Input {
    Empty,
    /// `/` 또는 `~`로 시작하는 입력. `in_folder`는 입력이 `/`로 끝나 폴더 안을 보라는 뜻입니다.
    Path {
        path: PathBuf,
        in_folder: bool,
    },
    /// 그 밖의 입력은 파일 이름 검색어입니다.
    Name(String),
}

pub(super) fn parse(input: &str, home: Option<&Path>) -> Input {
    let text = input.trim();
    if text.is_empty() {
        return Input::Empty;
    }
    let in_folder = text.ends_with('/');
    if text.starts_with('/') {
        return Input::Path {
            path: PathBuf::from(text),
            in_folder,
        };
    }
    let rest = if text == "~" {
        Some("")
    } else {
        text.strip_prefix("~/")
    };
    match (rest, home) {
        (Some(rest), Some(home)) => Input::Path {
            path: home.join(rest),
            // `~` 하나만 입력해도 홈 폴더 안을 보여 줍니다.
            in_folder: in_folder || rest.is_empty(),
        },
        _ => Input::Name(text.to_owned()),
    }
}

/// 검색 결과 한 줄.
#[derive(Debug, Eq, PartialEq)]
pub(super) struct Hit {
    pub path: PathBuf,
    /// 경로 모드에서만 나옵니다. 고르면 그 폴더 안으로 들어갑니다.
    pub is_dir: bool,
}

/// 작을수록 앞에 옵니다.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Match {
    /// 이름 전체 또는 확장자를 뺀 이름이 검색어와 같습니다.
    Exact,
    Prefix,
    Contains,
}

pub(super) fn match_name(name: &str, query: &str) -> Option<Match> {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    if name == query || stem == query {
        Some(Match::Exact)
    } else if name.starts_with(query) {
        Some(Match::Prefix)
    } else if name.contains(query) {
        Some(Match::Contains)
    } else {
        None
    }
}

/// 사용자가 직접 찾을 일이 드문 위치. 결과에는 남기되 뒤로 보냅니다.
fn is_secondary(path: &str, home: Option<&str>) -> bool {
    const SYSTEM: [&str; 7] = [
        "/System/",
        "/Library/",
        "/usr/",
        "/bin/",
        "/sbin/",
        "/private/",
        "/opt/",
    ];
    let user_library = home.is_some_and(|home| {
        path.strip_prefix(home)
            .is_some_and(|rest| rest.starts_with("/Library/"))
    });
    SYSTEM.iter().any(|prefix| path.starts_with(prefix)) || user_library || path.contains("/.")
}

/// 앱 번들 안의 파일은 앱의 일부라서 결과에서 뺍니다.
fn inside_app(path: &str) -> bool {
    path.contains(".app/")
}

/// Spotlight가 돌려준 `(경로, 접은 파일 이름)` 후보 가운데 검색어에 맞는 일반 파일을 순위대로 고릅니다.
pub(super) fn best_files(
    candidates: impl IntoIterator<Item = (String, String)>,
    query: &str,
    home: Option<&str>,
) -> Vec<Hit> {
    let mut ranked: Vec<_> = candidates
        .into_iter()
        .filter(|(path, _)| !inside_app(path))
        .filter_map(|(path, name)| {
            let quality = match_name(&name, query)?;
            let depth = path.matches('/').count();
            let key = (
                quality,
                is_secondary(&path, home),
                depth,
                name.chars().count(),
            );
            Some((key, path))
        })
        .collect();
    ranked.sort();
    ranked.dedup_by(|a, b| a.1 == b.1);
    ranked
        .into_iter()
        .map(|(_, path)| PathBuf::from(path))
        // 폴더와 앱 같은 번들은 Spotlight 결과에 섞여 오므로 여기서 걸러 냅니다.
        .filter(|path| path.is_file())
        .take(MAX_RESULTS)
        .map(|path| Hit {
            path,
            is_dir: false,
        })
        .collect()
}

/// 경로 입력을 Finder의 '폴더로 이동'처럼 자동완성합니다.
/// 정확한 파일 경로면 그 파일 하나를, 아니면 이름이 입력으로 시작하는 파일과 폴더를 돌려줍니다.
pub(super) fn complete_path(
    path: &Path,
    in_folder: bool,
    fold: impl Fn(&str) -> String,
) -> Vec<Hit> {
    if !in_folder && path.is_file() {
        return vec![Hit {
            path: path.to_owned(),
            is_dir: false,
        }];
    }
    let (folder, prefix) = if in_folder {
        (path, String::new())
    } else {
        match (path.parent(), path.file_name()) {
            (Some(parent), Some(name)) => (parent, fold(&name.to_string_lossy())),
            _ => (path, String::new()),
        }
    };
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let show_hidden = prefix.starts_with('.');
    let mut hits: Vec<_> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = fold(&entry.file_name().to_string_lossy());
            if !name.starts_with(&prefix) || (name.starts_with('.') && !show_hidden) {
                return None;
            }
            // 심볼릭 링크는 가리키는 대상의 종류를 따릅니다.
            let metadata = fs::metadata(entry.path()).ok()?;
            (metadata.is_file() || metadata.is_dir()).then(|| {
                let hit = Hit {
                    path: entry.path(),
                    is_dir: metadata.is_dir(),
                };
                ((Reverse(name == prefix), name), hit)
            })
        })
        .collect();
    hits.sort_by(|a, b| a.0.cmp(&b.0));
    hits.into_iter()
        .map(|(_, hit)| hit)
        .take(MAX_RESULTS)
        .collect()
}

/// Spotlight에 넘길 `LIKE` 패턴들. 결과는 모든 패턴에 맞아야 합니다.
///
/// Spotlight는 한글 바로 뒤에 `.`이 오는 패턴(`*회의록.txt*`)을 찾지 못하므로 `.`에서 나눠 넘기고,
/// 검색어 전체와의 일치는 `best_files`가 다시 확인합니다.
pub(super) fn like_patterns(query: &str) -> Vec<String> {
    let like = |part: &str| {
        let mut pattern = String::from("*");
        for c in part.chars() {
            // 와일드카드와 이스케이프 문자를 글자 그대로 찾게 합니다.
            if matches!(c, '*' | '?' | '\\') {
                pattern.push('\\');
            }
            pattern.push(c);
        }
        pattern.push('*');
        pattern
    };
    let parts: Vec<_> = query
        .split('.')
        .filter(|part| !part.is_empty())
        .map(like)
        .collect();
    if parts.is_empty() {
        vec![like(query)]
    } else {
        parts
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn fold(text: &str) -> String {
        text.to_lowercase()
    }

    /// 테스트가 끝나면 지우는 임시 폴더.
    struct Folder(PathBuf);

    impl Folder {
        fn new(files: &[&str], dirs: &[&str]) -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let root = std::env::temp_dir().join(format!(
                "moru-search-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&root).unwrap();
            for dir in dirs {
                fs::create_dir_all(root.join(dir)).unwrap();
            }
            for file in files {
                fs::write(root.join(file), b"x").unwrap();
            }
            Self(root)
        }

        fn path(&self, name: &str) -> String {
            self.0.join(name).to_string_lossy().into_owned()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn names(hits: &[Hit]) -> Vec<String> {
        hits.iter()
            .map(|hit| {
                let name = hit.path.file_name().unwrap().to_string_lossy().into_owned();
                if hit.is_dir {
                    name + "/"
                } else {
                    name
                }
            })
            .collect()
    }

    #[test]
    fn parses_paths_and_names() {
        let home = Path::new("/Users/me");
        assert_eq!(parse("  ", Some(home)), Input::Empty);
        assert_eq!(
            parse("/etc/hosts", Some(home)),
            Input::Path {
                path: "/etc/hosts".into(),
                in_folder: false
            }
        );
        assert_eq!(
            parse("~/Documents/", Some(home)),
            Input::Path {
                path: "/Users/me/Documents/".into(),
                in_folder: true
            }
        );
        assert_eq!(
            parse("~", Some(home)),
            Input::Path {
                path: "/Users/me/".into(),
                in_folder: true
            }
        );
        assert_eq!(parse(" 보고서 ", Some(home)), Input::Name("보고서".into()));
        assert_eq!(parse("~/a", None), Input::Name("~/a".into()));
        assert_eq!(parse("~other", Some(home)), Input::Name("~other".into()));
    }

    #[test]
    fn matches_whole_names_and_stems_first() {
        assert_eq!(match_name("readme.md", "readme"), Some(Match::Exact));
        assert_eq!(match_name("readme.md", "readme.md"), Some(Match::Exact));
        assert_eq!(match_name("readme.md", "read"), Some(Match::Prefix));
        assert_eq!(match_name("my-readme.md", "readme"), Some(Match::Contains));
        assert_eq!(match_name("보고서-최종.pdf", "최종"), Some(Match::Contains));
        assert_eq!(match_name("notes.txt", "readme"), None);
    }

    #[test]
    fn ranks_files_by_match_then_location() {
        let folder = Folder::new(
            &["readme.md", "readme-old.md", "my-readme.txt"],
            &["deep/er", "readme", "Tool.app/Contents"],
        );
        fs::write(folder.0.join("deep/er/readme.md"), b"x").unwrap();
        fs::write(folder.0.join("Tool.app/Contents/readme"), b"x").unwrap();
        let candidates = [
            "my-readme.txt",
            "deep/er/readme.md",
            "readme-old.md",
            "readme",
            "readme.md",
            "Tool.app/Contents/readme",
            "missing-readme.md",
        ]
        .map(|rel| {
            let name = rel.rsplit('/').next().unwrap().to_owned();
            (folder.path(rel), name)
        });
        let hits = best_files(candidates, "readme", None);
        let paths: Vec<_> = hits
            .iter()
            .map(|hit| hit.path.strip_prefix(&folder.0).unwrap().to_owned())
            .collect();
        // 폴더, 앱 번들 안의 파일, 사라진 파일은 빠집니다.
        assert_eq!(
            paths,
            [
                "readme.md",
                "deep/er/readme.md",
                "readme-old.md",
                "my-readme.txt"
            ]
            .map(PathBuf::from)
        );
    }

    #[test]
    fn system_and_hidden_locations_come_last() {
        let home = Some("/Users/me");
        assert!(is_secondary("/System/Library/a.txt", home));
        assert!(is_secondary("/Users/me/Library/Caches/a.txt", home));
        assert!(is_secondary("/Users/me/.config/a.txt", home));
        assert!(!is_secondary("/Users/me/Documents/a.txt", home));
        assert!(!is_secondary("/Users/me/LibraryNotes/a.txt", home));
    }

    #[test]
    fn completes_paths_like_finder() {
        let folder = Folder::new(
            &["Notes.md", "notebook.txt", ".hidden", "other"],
            &["notes"],
        );
        let complete = |input: &str| {
            let Input::Path { path, in_folder } = parse(input, None) else {
                panic!("경로 입력이어야 합니다");
            };
            names(&complete_path(&path, in_folder, fold))
        };
        let root = folder.0.to_string_lossy();
        assert_eq!(complete(&format!("{root}/Notes.md")), ["Notes.md"]);
        // 대소문자를 가리지 않고, 입력과 이름이 같은 항목을 먼저 보여 줍니다.
        assert_eq!(
            complete(&format!("{root}/note")),
            ["notebook.txt", "notes/", "Notes.md"]
        );
        assert_eq!(complete(&format!("{root}/notes")), ["notes/", "Notes.md"]);
        assert_eq!(
            complete(&format!("{root}/")),
            ["notebook.txt", "notes/", "Notes.md", "other"]
        );
        assert_eq!(complete(&format!("{root}/.h")), [".hidden"]);
        assert!(complete(&format!("{root}/missing/")).is_empty());
    }

    #[test]
    fn builds_spotlight_patterns() {
        assert_eq!(like_patterns("보고서"), ["*보고서*"]);
        assert_eq!(like_patterns(r"a*b?c\d"), [r"*a\*b\?c\\d*"]);
        assert_eq!(like_patterns("회의록.txt"), ["*회의록*", "*txt*"]);
        assert_eq!(like_patterns(".zshrc"), ["*zshrc*"]);
        assert_eq!(like_patterns(".."), ["*..*"]);
    }
}
