//! What a graph replay's output says about the cmocka cases that ran (#7808).
//!
//! The number of cases comes from the output itself, so that a new case in a C
//! test does not break the replay that runs it.

/// The number of cases of each cmocka group in `text`, in the order in which
/// the groups ended. `Err` says why the output does not show that every case
/// ran and passed.
///
/// `ctest -V` puts the number of the test before each line (`3: [  PASSED  ]`),
/// and with `-j` it mixes the lines of several tests.
pub(crate) fn passed_groups(text: &str) -> Result<Vec<usize>, String> {
    // For each test: the groups that began, and those that passed.
    let mut tests = std::collections::BTreeMap::<&str, [Vec<usize>; 2]>::new();
    let mut passed = Vec::new();
    for line in text.lines() {
        let Some((test, record)) = line.split_once('[') else {
            continue;
        };
        if record.starts_with("  FAILED  ]") || record.starts_with("  SKIPPED ]") {
            return Err(format!("a case did not pass ({line})"));
        }
        if let Some(cases) = number_before_tests(record, "Running ") {
            tests.entry(test).or_default()[0].push(cases);
        } else if let Some(cases) = number_before_tests(record, "  PASSED  ] ") {
            tests.entry(test).or_default()[1].push(cases);
            passed.push(cases);
        }
    }
    for (test, [began, ended]) in &tests {
        if began != ended || began.contains(&0) {
            return Err(format!(
                "groups of {began:?} cases ran and {ended:?} passed ({test:?})"
            ));
        }
    }
    if passed.is_empty() {
        return Err("no cmocka cases ran".into());
    }
    Ok(passed)
}

/// `N` in `<before>N test(s).`
fn number_before_tests(record: &str, before: &str) -> Option<usize> {
    let (_, rest) = record.split_once(before)?;
    rest.trim_end().strip_suffix(" test(s).")?.parse().ok()
}

/// Every case in the output of `name` passed, and there was one.
#[cfg(all(feature = "libobs-integration", target_os = "linux"))]
pub(crate) fn assert_all_passed(name: &str, text: &str) -> Vec<usize> {
    passed_groups(text).unwrap_or_else(|reason| panic!("{name}: {reason}: {text}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO: &str = "[==========] tests: Running 2 test(s).\n\
        [ RUN      ] a\n[       OK ] a\n[ RUN      ] b\n[       OK ] b\n\
        [==========] tests: 2 test(s) run.\n[  PASSED  ] 2 test(s).\n";

    #[test]
    fn replay_output_counts_each_group() {
        assert_eq!(passed_groups(TWO), Ok(vec![2]));
        let old = "[==========] Running 13 test(s).\r\n[==========] 13 test(s) run.\r\n[  PASSED  ] 13 test(s).\r\n";
        assert_eq!(passed_groups(&format!("{TWO}{old}")), Ok(vec![2, 13]));
    }

    #[test]
    fn replay_output_reads_ctest_lines_of_parallel_tests() {
        let text = "test 1\n    Start 1: test_a\ntest 2\n    Start 2: test_b\n\
            1: [==========] tests: Running 2 test(s).\n2: [==========] tests: Running 5 test(s).\n\
            2: [  PASSED  ] 5 test(s).\n1: [  PASSED  ] 2 test(s).\n\
            100% tests passed out of 2\n";
        assert_eq!(passed_groups(text), Ok(vec![5, 2]));
    }

    /// cmocka says "Running" on stdout and "PASSED" on stderr, and the replays
    /// put one after the other.
    #[test]
    fn replay_output_reads_one_stream_after_the_other() {
        let text = "[==========] tests: Running 2 test(s).\n[==========] tests: Running 5 test(s).\n\
            [  PASSED  ] 2 test(s).\n[  PASSED  ] 5 test(s).\n";
        assert_eq!(passed_groups(text), Ok(vec![2, 5]));
    }

    #[test]
    fn replay_output_needs_a_group_with_cases() {
        for text in [
            "",
            "100% tests passed, 0 tests failed out of 1",
            "[  PASSED  ] 2 test(s).",
            "[==========] tests: Running 0 test(s).\n[  PASSED  ] 0 test(s).",
        ] {
            assert!(passed_groups(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn replay_output_rejects_cases_that_did_not_pass() {
        for text in [
            // One failed.
            "[==========] tests: Running 2 test(s).\n[  FAILED  ] a\n[  PASSED  ] 1 test(s).",
            // One was skipped.
            "[==========] tests: Running 2 test(s).\n[  SKIPPED ] a\n[  PASSED  ] 1 test(s).",
            // The program ended in the second group.
            "[==========] tests: Running 2 test(s).\n[  PASSED  ] 2 test(s).\n\
             [==========] tests: Running 3 test(s).\n[ RUN      ] c",
            // A group that failed to set up.
            "[==========] tests: Running 1 test(s).\n[  FAILED  ] GROUP SETUP\n[  PASSED  ] 1 test(s).",
            // The end of one test is not the end of another.
            "1: [==========] tests: Running 2 test(s).\n2: [  PASSED  ] 2 test(s).",
        ] {
            assert!(passed_groups(text).is_err(), "{text:?}");
        }
    }
}
