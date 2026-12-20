# Runbook: Invariants, Proptest, and Edge-Case Discovery

This runbook covers the regular workflow for running property-based and
exhaustive invariant checks on `cmt`, triaging newly discovered counterexamples,
and defining or refining invariants as the offline heuristic grows.

## 1. Regular Execution

All test commands go through `just`:

```bash
just check              # format-check, clippy, unit tests, CLI tests, invariants (512 cases)
just proptest           # run invariants with 2,048 cases per property
just proptest 10000     # deep fuzz pass before major heuristic changes or releases
```

## 2. Current Invariant Catalog

Defined in `tests/invariants.rs`:

| Invariant | Scope | What it guarantees |
|---|---|---|
| Partition / conservation | `classify::group` | Every input `Change` appears in exactly one non-empty `Group`; no drops, no duplicates. |
| Valid-by-construction | `classify::group` + `Message::validate` | Every inferred `Group` (except `deps` with uninferable bumps) produces a commit message that passes `Message::validate()`. |
| Permutation invariance | `classify::group` | Shuffling the input `changes` slice produces the exact same `Vec<Group>` in the exact same order. |
| Scope well-formedness | `scope::scope` | Returned scopes are non-empty, lowercase, bounded in length, free of `/` or header-breaking chars, and order-independent. |
| Subject well-formedness | `subject::subject` | Non-empty, no trailing `.`, no newlines, and within the 72-char (and 100-char header) limit. |
| TOML bumps algebra | `bumps::bumps` | Reflexive (`bumps(x, x) == []`) and reversible (`a -> b` in forward iff `b -> a` in reverse). |
| Exhaustive category matrix | `classify::group` | All $2^{12} - 1 = 4,095$ non-empty subsets of the 12 `Category` variants satisfy partition, validity, and commit-ordering invariants. |

## 3. Triaging a New Counterexample

When `proptest` fails, it prints the **shrunk minimal failing input** and writes
a seed to `tests/invariants.proptest-regressions`.

1. **Read the minimal failing input** — proptest shrinks multi-file cases down
   to 1–2 paths.
2. **Classify the failure**:
   - **Code bug**: the heuristic violated a true invariant (e.g., generated a
     101-char header, returned `Some("")` for scope, depended on input order).
   - **Generator bug**: the generator produced an impossible git state (e.g.,
     duplicate destination paths in the same index, empty path `""`). Tighten
     the generator and document *why* that state is impossible in git.
   - **Spec ambiguity**: the invariant revealed an under-specified rule (e.g.,
     what should happen when `PLAN.md` is renamed, or when `release` and
     `source` appear in the same dirty tree). Decide the rule explicitly, update
     `README.md`, and encode it in both code and invariant.
3. **Fix and lock in**:
   - Add a targeted unit test in the owning module (`src/*.rs`) for the exact
     shrunk counterexample so it runs deterministically even without proptest.
   - Re-run `just proptest` (2,048+ cases) to see if fixing the first bug
     exposes a second layer of edge cases.
   - Remove `tests/invariants.proptest-regressions` once the regression is
     covered by a permanent unit test, or commit it if you want proptest to
     replay the exact seed.

## 4. Defining and Refining Invariants

Add or strengthen an invariant whenever you add a new heuristic capability:

- **New file category or lockfile parser**:
  1. Add a representative path to `arb_filename` / `arb_path` in
     `tests/invariants.rs`.
  2. Add the new `Category` (if any) to `exhaustive_all_4095_category_subsets`
     (doubling the matrix size — still milliseconds up to ~16 categories).
  3. Add an algebraic property for any new parser (e.g., reflexivity and
     reversibility for JSON/YAML lockfile bumps).
- **New commit type or subject heuristic**:
  1. Keep **valid-by-construction** strict: every newly inferred type/subject
     must pass `Message::validate()` without exceptions.
  2. Add an ordering assertion to the exhaustive matrix specifying where the
     new type sits relative to `build`, `deps`, `source`, `docs`, and `todo`.
- **New corpus / mined commit cases**:
  1. When mining commits from local repos (`git log --name-status`), feed each
     historical commit's `(changes, HEAD/index contents)` into `classify::group`
     and assert all invariants hold on real-world paths and repo layouts.
  2. Any real commit that triggers a surprise (wrong category, awkward subject,
     unexpected split) becomes a minimized fixture in `tests/` and a generator
     bias in `tests/invariants.rs`.

## 5. Escalating to Formal Modeling

Once the heuristic rules stabilize enough to capture precedence, `Also:`
tie-breaking, and build-order guarantees, promote the decision table and state
transitions into a formal model (tracked in `ROADMAP.md`) so reachability,
predicate overlap, and commit-order safety are checked exhaustively rather than
only by sampling.
