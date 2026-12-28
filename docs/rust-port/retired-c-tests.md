# Ledger of retired C tests

`ci/retired_c_tests.py` fails `./lint` when a cmocka case or target disappears
without a row in `ci/retired-c-tests/<issue>.json` (#7813). When a C test may be
retired at all is in the [testing policy](testing-policy.md). This page is about
the ledger and the check.

```sh
uv run ci/retired_c_tests.py                                # the check
uv run ci/retired_c_tests.py --list test/cmocka/test_view.c # its cases, as the rows name them
```

## A ledger file

One file for each PR, named after the issue: `7713.json`, or `7713-b.json` for a
second PR. The names in this example are made up:

```json
{
  "rows": [
    {
      "file": "test/cmocka/test_view_fields.c",
      "case": "set_source_releases_the_old_one",
      "kind": "private-field",
      "checks": [
        {
          "check": "the channel holds the new source and the old one loses its reference",
          "rust_tests": ["rust/obs-core/tests/obs_core/view.rs::replacing_a_source_releases_the_old_one"]
        },
        {
          "check": "channels is at the offset the C reference has",
          "layout_only": "no C reads the field after #7713"
        }
      ],
      "guards": "#6149"
    },
    {
      "file": "test/cmocka/test_view_fields.c",
      "case": "index_is_bounded",
      "kind": "private-function",
      "checks": [
        {
          "check": "channel 64 is refused",
          "rust_tests": ["rust/obs-core/src/view.rs::tests::channel_64_is_refused"]
        }
      ]
    },
    {
      "target": "test_view_steps",
      "kind": "c-only-twin",
      "twin": "test_view_steps_rust"
    },
    {
      "target": "test_view_settings",
      "kind": "feature-removed",
      "decided": "#7000",
      "removed": "the view settings page, in the C and in the Rust code"
    }
  ]
}
```

- A **case** row has the C file, the case, its kind and one entry for each thing
  the case checked. Each entry names the Rust tests that check it now, or gives
  the reason in `layout_only` when it checked only a private layout. `guards` is
  the issue of the bug the case was written for, if any.
- A **target** row is for a target that goes while its cases stay
  (`c-only-twin`: `twin` runs the same source against Rust), or for a target
  without cmocka cases, which takes `checks` as a case does.
- A **`feature-removed`** row is for a case or target that goes because the
  maintainer removed the feature it tested, as #5989 did with the source
  profiler setting. `decided` is the issue or PR with that decision, `removed`
  says what was removed. It names no Rust tests. **A port never uses this
  kind:** there the feature stays, and its checks move to Rust tests.
- A Rust test is `<file>.rs::<name>`, with its inline modules if the name alone
  is ambiguous. Tests in `mod` blocks and in macro calls such as `proptest!` are
  found. A test whose name a `macro_rules!` macro builds is not: name another
  test, or write that one out.

Rows stay after the merge. They fail later if somebody removes or ignores a Rust
test they name: point the row at the test that replaced it.

## What the check decides

- It compares with the merge base, in CI with the base of the merge-queue group
  or of the pull request. A case is there while a target that a test runs
  compiles its file, so a removed graph entry counts like a removed case.
- A case that moved or was renamed with the same body is not retired. The check
  prints it as `moved`.
- It refuses to retire a case if its file includes only installed headers and
  its target links only libobs, unless its feature was removed. It refuses any
  obs-websocket test.
- It refuses a `feature-removed` row without the number of an issue or PR. It
  does not read that issue.
- A registration it cannot read is an error. Teach the script the form.

## What stays with the reviewer

- For a `feature-removed` row: open the issue or PR and confirm that the
  maintainer really decided the removal, and that the code is gone from both the
  C and the Rust side.
- A case in a file that includes a private header may itself use only the public
  API. The check prints such cases with the reason it let them pass.
- Whether the named Rust tests check the same things, at the same level.
- Whether a case that stays lost an assertion, or a target runs on fewer hosts
  or under a condition (`requires`, `#ifdef`) that is never true.
- Whether a test covers a public layout.
- Whether a Rust test is compiled: its file must be in the module tree and its
  `#[cfg]` true somewhere.
