use crate::change::{Change, Status};

const MAX_LEN: usize = 72;

/// Mechanical subject: `<verb> <path>` for one change, `<verb> <N> files in
/// <dir>` for several, shortened when it would run past 72 characters.
pub fn subject(changes: &[Change]) -> String {
    subject_within(changes, MAX_LEN)
}

/// Mechanical subject guaranteed to be non-empty, free of newlines and trailing
/// periods, and at most `max_len` characters (capped at `MAX_LEN`).
pub fn subject_within(changes: &[Change], max_len: usize) -> String {
    let limit = max_len.min(MAX_LEN);
    let verb = verb(changes);
    if let [only] = changes {
        let full = match &only.status {
            Status::Renamed { from } => format!("rename {from} to {}", only.path),
            _ => format!("{verb} {}", only.path),
        };
        if is_valid(&full, limit) {
            return full;
        }
        let short = format!("{verb} {}", basename(&only.path));
        if is_valid(&short, limit) {
            return short;
        }
        return format!("{verb} 1 file");
    }
    let n = changes.len();
    if let Some(dir) = common_dir(changes) {
        let with_dir = format!("{verb} {n} files in {dir}");
        if is_valid(&with_dir, limit) {
            return with_dir;
        }
    }
    format!("{verb} {n} files")
}

fn is_valid(s: &str, max_len: usize) -> bool {
    !s.is_empty() && !s.ends_with('.') && !s.contains(['\n', '\r']) && s.chars().count() <= max_len
}

fn verb(changes: &[Change]) -> &'static str {
    let all = |pred: fn(&Status) -> bool| changes.iter().all(|c| pred(&c.status));
    if all(|s| *s == Status::Added) {
        "add"
    } else if all(|s| *s == Status::Deleted) {
        "remove"
    } else if all(|s| matches!(s, Status::Renamed { .. })) {
        "rename"
    } else {
        "update"
    }
}

fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Longest directory prefix shared by every path; `None` at the repo root.
fn common_dir(changes: &[Change]) -> Option<String> {
    let mut common: Option<Vec<&str>> = None;
    for change in changes {
        let mut dirs: Vec<&str> = change.path.split('/').collect();
        dirs.pop();
        common = Some(match common {
            None => dirs,
            Some(seen) => seen
                .iter()
                .zip(&dirs)
                .take_while(|(a, b)| a == b)
                .map(|(a, _)| *a)
                .collect(),
        });
    }
    let dirs = common?;
    if dirs.is_empty() {
        None
    } else {
        Some(dirs.join("/"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(path: &str, status: Status) -> Change {
        Change {
            path: path.into(),
            status,
        }
    }

    #[test]
    fn single_change_names_the_path_with_its_verb() {
        assert_eq!(
            subject(&[change("src/a.rs", Status::Added)]),
            "add src/a.rs"
        );
        assert_eq!(
            subject(&[change("src/a.rs", Status::Modified)]),
            "update src/a.rs"
        );
        assert_eq!(
            subject(&[change("src/a.rs", Status::Deleted)]),
            "remove src/a.rs"
        );
    }

    #[test]
    fn rename_names_both_paths() {
        assert_eq!(
            subject(&[change(
                "src/b.rs",
                Status::Renamed {
                    from: "src/a.rs".into()
                }
            )]),
            "rename src/a.rs to src/b.rs"
        );
    }

    #[test]
    fn mixed_statuses_are_an_update() {
        assert_eq!(
            subject(&[
                change("src/a.rs", Status::Added),
                change("src/b.rs", Status::Deleted),
            ]),
            "update 2 files in src"
        );
    }

    #[test]
    fn uniform_statuses_keep_their_verb_across_files() {
        assert_eq!(
            subject(&[
                change("src/a.rs", Status::Deleted),
                change("src/b.rs", Status::Deleted),
            ]),
            "remove 2 files in src"
        );
    }

    #[test]
    fn no_common_directory_drops_the_location() {
        assert_eq!(
            subject(&[
                change("src/a.rs", Status::Modified),
                change("README.md", Status::Modified),
            ]),
            "update 2 files"
        );
    }

    #[test]
    fn long_single_path_falls_back_to_basename() {
        let path = format!("{}/x.rs", "d".repeat(70));
        assert_eq!(subject(&[change(&path, Status::Modified)]), "update x.rs");
    }

    #[test]
    fn long_common_directory_falls_back_to_count() {
        let dir = "d".repeat(70);
        assert_eq!(
            subject(&[
                change(&format!("{dir}/a.rs"), Status::Modified),
                change(&format!("{dir}/b.rs"), Status::Modified),
            ]),
            "update 2 files"
        );
    }

    #[test]
    fn overlong_basename_and_trailing_period_fall_back_to_count() {
        let long_base = format!("{}.rs", "a".repeat(70));
        assert_eq!(
            subject(&[change(&long_base, Status::Modified)]),
            "update 1 file"
        );
        assert_eq!(subject(&[change("trailing.", Status::Added)]), "add 1 file");
    }

    #[test]
    fn subject_within_respects_budgets_below_the_default() {
        let one = [change("src/some/deep/path/file.rs", Status::Modified)];
        assert_eq!(
            subject_within(&one, 40),
            "update src/some/deep/path/file.rs"
        );
        assert_eq!(subject_within(&one, 20), "update file.rs");
        let many = [
            change("src/a/x.rs", Status::Added),
            change("src/a/y.rs", Status::Added),
        ];
        assert_eq!(subject_within(&many, 72), "add 2 files in src/a");
        assert_eq!(subject_within(&many, 15), "add 2 files");
    }
}
