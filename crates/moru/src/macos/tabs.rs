//! 한 칸에 열어 둔 탭의 순서와 활성 탭. 화면과 떨어진 순수한 규칙만 담습니다.
use std::path::Path;

/// 탭 목록과 지금 보이는 탭의 위치.
pub(super) struct TabList<T> {
    items: Vec<T>,
    active: Option<usize>,
}

impl<T> Default for TabList<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            active: None,
        }
    }
}

impl<T> TabList<T> {
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn active(&self) -> Option<usize> {
        self.active
    }

    pub fn get_mut(&mut self, index: usize) -> Option<&mut T> {
        self.items.get_mut(index)
    }

    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.items.iter()
    }

    pub fn position(&self, found: impl Fn(&T) -> bool) -> Option<usize> {
        self.items.iter().position(found)
    }

    /// 지금 탭 바로 오른쪽에 새 탭을 넣고 그 탭을 보이게 합니다. 위치를 돌려줍니다.
    pub fn open(&mut self, item: T) -> usize {
        let at = self.active.map_or(self.items.len(), |i| i + 1);
        self.items.insert(at, item);
        self.active = Some(at);
        at
    }

    /// 범위 밖의 위치는 무시합니다.
    pub fn set_active(&mut self, index: usize) {
        if index < self.items.len() {
            self.active = Some(index);
        }
    }

    /// 탭을 닫습니다. 보이던 탭을 닫으면 오른쪽 탭, 없으면 왼쪽 탭이 보입니다.
    pub fn remove(&mut self, index: usize) -> Option<T> {
        if index >= self.items.len() {
            return None;
        }
        let item = self.items.remove(index);
        self.active = match self.active {
            _ if self.items.is_empty() => None,
            Some(active) if active > index => Some(active - 1),
            Some(active) if active == index => Some(index.min(self.items.len() - 1)),
            other => other,
        };
        Some(item)
    }

    /// 다음(또는 이전) 탭의 위치. 끝에서는 반대쪽 끝으로 돌아갑니다.
    pub fn neighbor(&self, forward: bool) -> Option<usize> {
        let active = self.active?;
        let len = self.items.len();
        (len > 1).then(|| {
            if forward {
                (active + 1) % len
            } else {
                (active + len - 1) % len
            }
        })
    }
}

/// 탭에 보일 이름. 이름이 같은 파일이 여럿이면 VS Code처럼 상위 폴더 이름을 덧붙입니다.
pub(super) fn tab_names(paths: &[&Path]) -> Vec<String> {
    let name = |path: &Path| {
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned())
    };
    let names: Vec<String> = paths.iter().map(|path| name(path)).collect();
    names
        .iter()
        .zip(paths)
        .map(|(own, path)| {
            let shared = names.iter().filter(|other| *other == own).count() > 1;
            let parent = path.parent().and_then(Path::file_name);
            match parent {
                Some(parent) if shared => format!("{own} · {}", parent.to_string_lossy()),
                _ => own.clone(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_tabs_by_file_and_tells_same_names_apart() {
        let paths = [
            Path::new("/work/app/README.md"),
            Path::new("/work/lib/README.md"),
            Path::new("/work/notes.txt"),
        ];
        assert_eq!(
            tab_names(&paths),
            ["README.md · app", "README.md · lib", "notes.txt"]
        );
        assert_eq!(tab_names(&[Path::new("/")]), ["/"]);
    }

    fn tabs(names: &[&'static str], active: usize) -> TabList<&'static str> {
        let mut list = TabList::default();
        for name in names {
            list.open(*name);
        }
        list.set_active(active);
        list
    }

    fn names(list: &TabList<&'static str>) -> Vec<&'static str> {
        list.iter().copied().collect()
    }

    #[test]
    fn opens_new_tabs_right_of_the_current_one() {
        let mut list = TabList::default();
        assert_eq!(list.active(), None);
        assert_eq!(list.open("a"), 0);
        assert_eq!(list.open("b"), 1);
        list.set_active(0);
        assert_eq!(list.open("c"), 1);
        assert_eq!(names(&list), ["a", "c", "b"]);
        assert_eq!(list.active(), Some(1));
    }

    #[test]
    fn closing_the_current_tab_shows_the_right_then_the_left_one() {
        let mut list = tabs(&["a", "b", "c"], 1);
        assert_eq!(list.remove(1), Some("b"));
        assert_eq!((names(&list), list.active()), (vec!["a", "c"], Some(1)));
        assert_eq!(list.remove(1), Some("c"));
        assert_eq!((names(&list), list.active()), (vec!["a"], Some(0)));
        assert_eq!(list.remove(0), Some("a"));
        assert_eq!((list.len(), list.active()), (0, None));
    }

    #[test]
    fn closing_another_tab_keeps_the_current_one() {
        let mut list = tabs(&["a", "b", "c"], 2);
        list.remove(0);
        assert_eq!(list.active(), Some(1));
        list.remove(1);
        assert_eq!(list.active(), Some(0));
        let mut list = tabs(&["a", "b", "c"], 0);
        list.remove(2);
        assert_eq!(list.active(), Some(0));
        assert_eq!(list.remove(5), None);
    }

    #[test]
    fn steps_through_tabs_and_wraps_around() {
        let list = tabs(&["a", "b", "c"], 2);
        assert_eq!(list.neighbor(true), Some(0));
        assert_eq!(list.neighbor(false), Some(1));
        assert_eq!(tabs(&["a"], 0).neighbor(true), None);
        assert_eq!(TabList::<&str>::default().neighbor(false), None);
    }

    #[test]
    fn ignores_an_out_of_range_tab() {
        let mut list = tabs(&["a", "b"], 0);
        list.set_active(9);
        assert_eq!(list.active(), Some(0));
        assert!(list.get_mut(9).is_none());
        assert_eq!(list.position(|name| *name == "b"), Some(1));
    }
}
