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

    /// `at` 자리에 탭을 넣고 그 탭을 보이게 합니다. 끝을 넘으면 맨 끝에 넣습니다.
    pub fn insert(&mut self, at: usize, item: T) -> usize {
        let at = at.min(self.items.len());
        self.items.insert(at, item);
        self.active = Some(at);
        at
    }

    /// `from` 탭을 끌어 `to` 자리(옮기기 전 기준, 0부터 탭 개수까지) 앞에 놓습니다.
    /// 보이던 탭은 옮긴 뒤에도 같은 탭이 보입니다. 옮긴 탭의 새 위치를 돌려줍니다.
    pub fn move_item(&mut self, from: usize, to: usize) -> Option<usize> {
        if from >= self.items.len() {
            return None;
        }
        let to = to.min(self.items.len());
        // 자기 뒤 칸으로 옮기면, 자기를 뺀 만큼 한 칸 당겨집니다.
        let dest = if to > from { to - 1 } else { to };
        let item = self.items.remove(from);
        self.items.insert(dest, item);
        self.active = self.active.map(|active| {
            if active == from {
                dest
            } else if from < active && active <= dest {
                active - 1
            } else if dest <= active && active < from {
                active + 1
            } else {
                active
            }
        });
        Some(dest)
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

/// 탭을 칸의 보기 영역에 놓았을 때 할 일.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ContentDrop {
    /// 화면을 나누고 오른쪽 새 칸으로 옮깁니다.
    Split,
    /// 놓은 칸으로 옮깁니다.
    Move,
}

/// 탭을 보기 영역에 놓았을 때 할 일. 자기 칸에 놓으면 나누되, 탭이 하나뿐이면 나눌 게
/// 없습니다. 이미 나눈 창(칸은 둘까지)에서는 다른 칸에 놓을 때만 옮깁니다.
pub(super) fn content_drop(
    same_pane: bool,
    split: bool,
    source_tabs: usize,
) -> Option<ContentDrop> {
    match (same_pane, split) {
        (false, _) => Some(ContentDrop::Move),
        (true, false) if source_tabs > 1 => Some(ContentDrop::Split),
        _ => None,
    }
}

/// 탭 막대에서 `x`에 놓을 때 들어갈 자리: 가운데가 `x`보다 왼쪽인 탭의 수.
pub(super) fn insertion_index(centers: &[f64], x: f64) -> usize {
    centers.iter().filter(|&&center| center < x).count()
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
    fn inserts_a_moved_in_tab_where_it_was_dropped() {
        let mut list = tabs(&["a", "b"], 0);
        assert_eq!(list.insert(1, "x"), 1);
        assert_eq!(
            (names(&list), list.active()),
            (vec!["a", "x", "b"], Some(1))
        );
        assert_eq!(list.insert(9, "y"), 3);
        assert_eq!(names(&list), ["a", "x", "b", "y"]);
    }

    #[test]
    fn drags_a_tab_to_a_new_place_keeping_the_shown_one() {
        // 오른쪽으로: c를 a 앞(0)이 아니라 끝(3)으로.
        let mut list = tabs(&["a", "b", "c"], 0);
        assert_eq!(list.move_item(0, 3), Some(2));
        assert_eq!(
            (names(&list), list.active()),
            (vec!["b", "c", "a"], Some(2))
        );
        // 왼쪽으로: 보이는 탭 b(1)는 한 칸 밀립니다.
        let mut list = tabs(&["a", "b", "c"], 1);
        assert_eq!(list.move_item(2, 0), Some(0));
        assert_eq!(
            (names(&list), list.active()),
            (vec!["c", "a", "b"], Some(2))
        );
        // 보이는 탭 b(1)를 앞질러 오른쪽으로 옮기면 한 칸 당겨집니다.
        let mut list = tabs(&["a", "b", "c"], 1);
        assert_eq!(list.move_item(0, 2), Some(1));
        assert_eq!(
            (names(&list), list.active()),
            (vec!["b", "a", "c"], Some(0))
        );
        // 제자리에 놓으면 그대로입니다.
        let mut list = tabs(&["a", "b", "c"], 2);
        assert_eq!(list.move_item(1, 2), Some(1));
        assert_eq!(list.move_item(1, 1), Some(1));
        assert_eq!(
            (names(&list), list.active()),
            (vec!["a", "b", "c"], Some(2))
        );
        assert_eq!(list.move_item(7, 0), None);
    }

    #[test]
    fn splits_on_its_own_pane_and_moves_to_the_other() {
        use ContentDrop::*;
        assert_eq!(content_drop(true, false, 3), Some(Split));
        assert_eq!(content_drop(true, false, 1), None);
        assert_eq!(content_drop(true, true, 3), None);
        assert_eq!(content_drop(false, true, 1), Some(Move));
    }

    #[test]
    fn drops_between_tabs_by_their_centers() {
        let centers = [50.0, 150.0, 250.0];
        assert_eq!(insertion_index(&centers, 10.0), 0);
        assert_eq!(insertion_index(&centers, 120.0), 1);
        assert_eq!(insertion_index(&centers, 999.0), 3);
        assert_eq!(insertion_index(&[], 40.0), 0);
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
