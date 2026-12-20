use std::collections::{BTreeMap, BTreeSet};

use cmt::bumps;
use cmt::change::{Change, Status};
use cmt::classify::{self, Category, Group};
use cmt::message::{CommitType, Message};
use cmt::{scope, subject};
use proptest::prelude::*;

/// Realistic path segments mixed with adversarial edge-case names.
fn arb_segment() -> impl Strategy<Value = String> {
    prop_oneof![
        4 => "[a-z][a-z0-9_-]{0,12}",
        2 => prop::sample::select(vec![
            "src", "lib", "crates", "packages", "docs", "tests", "test",
            "__tests__", "spec", "decisions", ".github", "workflows",
            ".husky", ".cargo", "Parser", "Core",
        ]).prop_map(String::from),
        1 => "[a-zA-Z0-9._-]{1,40}",
        1 => "[a-z]{50,90}",
        1 => Just(String::new()),
    ]
}

fn arb_filename() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => "[a-z][a-z0-9_-]{0,12}\\.(rs|ts|py|go|md|txt|json|yml|toml)",
        2 => prop::sample::select(vec![
            "TODO.md",
            "PLAN.md",
            "CHANGELOG.md",
            "README.md",
            "Cargo.toml",
            "Cargo.lock",
            "package.json",
            "package-lock.json",
            "justfile",
            "Makefile",
            "Dockerfile",
            ".gitignore",
            ".gitattributes",
            "foo_test.go",
            "foo.test.ts",
            "test_bar.py",
            "2026-09-06-example.md",
            "trailing.",
            "a",
        ]).prop_map(String::from),
        1 => "[a-z]{60,110}\\.rs",
    ]
}

fn arb_path() -> impl Strategy<Value = String> {
    prop_oneof![
        2 => arb_filename(),
        4 => (prop::collection::vec(arb_segment(), 1..=4), arb_filename())
            .prop_map(|(mut dirs, file)| {
                dirs.push(file);
                dirs.join("/")
            }),
        1 => Just("docs/decisions/2026-09-06-some-decision.md".to_string()),
        1 => Just(".github/workflows/ci.yml".to_string()),
    ]
}

fn arb_status() -> impl Strategy<Value = Status> {
    prop_oneof![
        3 => Just(Status::Added),
        4 => Just(Status::Modified),
        2 => Just(Status::Deleted),
        2 => arb_path().prop_map(|from| Status::Renamed { from }),
    ]
}

/// Generate a non-empty list of changes with distinct destination paths
/// (matching git's index, where each path appears at most once).
fn arb_changes() -> impl Strategy<Value = Vec<Change>> {
    prop::collection::btree_map(arb_path(), arb_status(), 1..=12).prop_map(|map| {
        map.into_iter()
            .filter(|(path, _)| !path.is_empty())
            .map(|(path, status)| Change { path, status })
            .collect()
    })
}

fn message_from_group(g: &Group) -> Message {
    let mut m = Message::new(g.kind, g.scope.clone(), g.subject.clone());
    if g.kind == CommitType::Deps {
        m.bumps = g.bumps.clone();
    }
    m
}

fn assert_partition(changes: &[Change], groups: &[Group]) {
    let mut expected: BTreeMap<&str, &Status> = BTreeMap::new();
    for c in changes {
        expected.insert(c.path.as_str(), &c.status);
    }
    let mut seen: BTreeMap<&str, &Status> = BTreeMap::new();
    for g in groups {
        assert!(!g.changes.is_empty(), "empty group emitted: {g:?}");
        for c in &g.changes {
            let prev = seen.insert(c.path.as_str(), &c.status);
            assert!(
                prev.is_none(),
                "duplicate change in output groups: {}",
                c.path
            );
        }
    }
    assert_eq!(seen, expected, "groups do not partition input changes");
}

fn assert_groups_valid(groups: &[Group]) {
    let source_groups = groups.iter().filter(|g| g.source).count();
    assert!(
        source_groups <= 1,
        "expected at most 1 source group, got {source_groups}"
    );
    for g in groups {
        if let Some(s) = &g.scope {
            assert!(!s.is_empty(), "empty scope in group: {g:?}");
            assert_eq!(s, &s.to_lowercase(), "non-lowercase scope in group: {g:?}");
            assert!(!s.contains('/'), "slash in scope: {g:?}");
        }
        let msg = message_from_group(g);
        if g.kind == CommitType::Deps && g.bumps.is_empty() {
            assert!(
                msg.validate().is_err(),
                "deps without bumps should fail validation"
            );
        } else {
            assert_eq!(
                msg.validate(),
                Ok(()),
                "inferred group failed Message::validate(): {g:?}\nheader: {:?}",
                msg.header()
            );
        }
    }
}

fn none_reader(_: &str) -> Option<String> {
    None
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn group_partitions_all_changes(changes in arb_changes()) {
        let groups = classify::group(&changes, &none_reader);
        assert_partition(&changes, &groups);
    }

    #[test]
    fn inferred_groups_pass_validation(changes in arb_changes()) {
        let groups = classify::group(&changes, &none_reader);
        assert_groups_valid(&groups);
    }

    #[test]
    fn group_is_permutation_invariant(
        changes in arb_changes(),
        seed in any::<u64>(),
    ) {
        let mut shuffled = changes.clone();
        // Deterministic Fisher-Yates shuffle from proptest seed.
        let mut state = seed;
        for i in (1..shuffled.len()).rev() {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let j = (state as usize) % (i + 1);
            shuffled.swap(i, j);
        }
        let a = classify::group(&changes, &none_reader);
        let b = classify::group(&shuffled, &none_reader);
        prop_assert_eq!(a, b);
    }

    #[test]
    fn scope_is_well_formed_and_order_independent(
        paths in prop::collection::vec(arb_path(), 0..=8),
    ) {
        let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
        let result = scope::scope(&refs);
        if let Some(ref s) = result {
            prop_assert!(!s.is_empty(), "scope returned empty string for {paths:?}");
            prop_assert_eq!(s, &s.to_lowercase());
            prop_assert!(!s.contains('/'));
        }
        let rev: Vec<&str> = refs.iter().rev().copied().collect();
        prop_assert_eq!(scope::scope(&rev), result);
    }

    #[test]
    fn subject_is_well_formed(changes in arb_changes()) {
        prop_assume!(!changes.is_empty());
        let s = subject::subject(&changes);
        prop_assert!(!s.is_empty(), "empty subject for {changes:?}");
        prop_assert!(!s.ends_with('.'), "trailing period in subject {s:?} for {changes:?}");
        prop_assert!(!s.contains('\n') && !s.contains('\r'));
        prop_assert!(
            s.chars().count() <= 72,
            "subject exceeded 72 chars ({}): {s:?}",
            s.chars().count()
        );
    }

    #[test]
    fn bumps_is_reflexive_and_reversible(
        pkgs_before in prop::collection::vec(("[a-z][a-z0-9_-]{0,10}", "[0-9]+\\.[0-9]+\\.[0-9]+"), 0..=8),
        pkgs_after in prop::collection::vec(("[a-z][a-z0-9_-]{0,10}", "[0-9]+\\.[0-9]+\\.[0-9]+"), 0..=8),
    ) {
        let render = |pkgs: &[(String, String)]| {
            pkgs.iter()
                .map(|(n, v)| format!("[[package]]\nname = \"{n}\"\nversion = \"{v}\"\n"))
                .collect::<Vec<_>>()
                .join("\n")
        };
        let before = render(&pkgs_before);
        let after = render(&pkgs_after);

        prop_assert!(bumps::bumps(&before, &before).is_empty());

        let fwd = bumps::bumps(&before, &after);
        let rev = bumps::bumps(&after, &before);
        let flipped: BTreeSet<String> = rev
            .iter()
            .map(|line| {
                let (pkg, versions) = line.split_once(' ').unwrap();
                let (from, to) = versions.split_once(" -> ").unwrap();
                format!("{pkg} {to} -> {from}")
            })
            .collect();
        let fwd_set: BTreeSet<String> = fwd.into_iter().collect();
        prop_assert_eq!(fwd_set, flipped);
    }
}

/// Reader that serves long and malformed lifecycle ids and version headings,
/// the inputs that reach the truncation and validation paths.
fn lifecycle_reader(tail: String, version: String) -> impl Fn(&str) -> Option<String> {
    move |spec: &str| {
        let id = format!("2026-09-06-{tail}");
        match spec {
            "HEAD:PLAN.md" | ":PLAN.md" => Some(format!("spec: docs/decisions/{id}.md")),
            "HEAD:CHANGELOG.md" => Some("## [Unreleased]\n".to_string()),
            ":CHANGELOG.md" => Some(format!("## [Unreleased]\n## [{version}]\n")),
            s if s.starts_with(":docs/decisions/") => {
                Some("## Status\n\n**accepted**\n".to_string())
            }
            s if s.starts_with("HEAD:docs/decisions/") => {
                Some("## Status\n\n**draft**\n".to_string())
            }
            _ => None,
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn long_lifecycle_ids_and_versions_pass_validation(
        tail in "[a-z0-9][a-z0-9.-]{0,160}",
        version in "[v0-9][0-9a-z.\\- ]{0,120}",
        plan in prop::sample::select(vec![Status::Added, Status::Deleted]),
        decision in prop::sample::select(vec![Status::Added, Status::Modified]),
    ) {
        let changes = vec![
            Change { path: format!("docs/decisions/2026-09-06-{tail}.md"), status: decision },
            Change { path: "PLAN.md".into(), status: plan },
            Change { path: "CHANGELOG.md".into(), status: Status::Modified },
            Change { path: "Cargo.toml".into(), status: Status::Modified },
        ];
        let reader = lifecycle_reader(tail, version);
        let groups = classify::group(&changes, &reader);
        assert_partition(&changes, &groups);
        assert_groups_valid(&groups);
    }
}

#[test]
fn empty_changes_produce_empty_groups() {
    assert!(classify::group(&[], &none_reader).is_empty());
}

#[test]
fn exhaustive_all_4095_category_subsets() {
    // Representative change for each of the 12 Category variants.
    let representatives: [(Category, Change); 12] = [
        (
            Category::Todo,
            Change {
                path: "TODO.md".into(),
                status: Status::Modified,
            },
        ),
        (
            Category::Plan,
            Change {
                path: "PLAN.md".into(),
                status: Status::Added,
            },
        ),
        (
            Category::Changelog,
            Change {
                path: "CHANGELOG.md".into(),
                status: Status::Modified,
            },
        ),
        (
            Category::Decision,
            Change {
                path: "docs/decisions/2026-09-06-example.md".into(),
                status: Status::Added,
            },
        ),
        (
            Category::Ignore,
            Change {
                path: ".gitignore".into(),
                status: Status::Modified,
            },
        ),
        (
            Category::Ci,
            Change {
                path: ".github/workflows/ci.yml".into(),
                status: Status::Modified,
            },
        ),
        (
            Category::Lock,
            Change {
                path: "Cargo.lock".into(),
                status: Status::Modified,
            },
        ),
        (
            Category::Manifest,
            Change {
                path: "Cargo.toml".into(),
                status: Status::Modified,
            },
        ),
        (
            Category::Test,
            Change {
                path: "tests/unit.rs".into(),
                status: Status::Modified,
            },
        ),
        (
            Category::Docs,
            Change {
                path: "README.md".into(),
                status: Status::Modified,
            },
        ),
        (
            Category::Build,
            Change {
                path: "justfile".into(),
                status: Status::Modified,
            },
        ),
        (
            Category::Source,
            Change {
                path: "src/lib.rs".into(),
                status: Status::Modified,
            },
        ),
    ];

    for (cat, change) in &representatives {
        assert_eq!(classify::category(change), *cat);
    }

    let reader = |spec: &str| match spec {
        "HEAD:Cargo.lock" => Some("[[package]]\nname = \"a\"\nversion = \"1.0.0\"\n".into()),
        ":Cargo.lock" => Some("[[package]]\nname = \"a\"\nversion = \"1.0.1\"\n".into()),
        "HEAD:CHANGELOG.md" => Some("## [Unreleased]\n".into()),
        ":CHANGELOG.md" => Some("## [Unreleased]\n\n## [0.2.0]\n".into()),
        ":PLAN.md" => Some("docs/decisions/2026-09-06-example.md".into()),
        _ => None,
    };

    for mask in 1u16..(1u16 << 12) {
        let changes: Vec<Change> = representatives
            .iter()
            .enumerate()
            .filter(|(bit, _)| (mask & (1 << bit)) != 0)
            .map(|(_, (_, c))| c.clone())
            .collect();

        let groups = classify::group(&changes, &reader);
        assert_partition(&changes, &groups);
        assert_groups_valid(&groups);

        // Ordering invariants:
        // - todo is always last if present
        if let Some(todo_pos) = groups.iter().position(|g| g.kind == CommitType::Todo) {
            assert_eq!(
                todo_pos,
                groups.len() - 1,
                "todo not last for mask {mask:#x}"
            );
        }
        // - decision and plan always precede source/refactor
        if let Some(src_pos) = groups.iter().position(|g| g.source) {
            for (i, g) in groups.iter().enumerate() {
                if matches!(
                    g.kind,
                    CommitType::Decision | CommitType::Plan | CommitType::Build | CommitType::Deps
                ) {
                    assert!(
                        i < src_pos,
                        "{:?} at {i} came after source at {src_pos} for mask {mask:#x}",
                        g.kind
                    );
                }
            }
        }
    }
}
