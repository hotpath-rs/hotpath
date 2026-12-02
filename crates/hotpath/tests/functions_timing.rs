#[path = "common/support.rs"]
mod common;

#[cfg(test)]
pub mod tests {
    use std::process::Command;

    use crate::common::example::Example;
    use crate::common::{assert_contains_all, first_json_value};

    fn example(name: &str) -> Example {
        Example::new("test-tokio-async", name).env("HOTPATH_REPORT", "functions-timing")
    }

    // cargo run -p test-tokio-async --example basic --features hotpath
    #[test]
    fn test_basic_output() {
        let stdout = example("basic").stdout();

        assert_contains_all(
            &stdout,
            &[
                "custom_block",
                "basic::sync_function",
                "basic::async_function",
                "p95",
                "total",
                "percent_total",
            ],
        );
    }

    // cargo run -p test-tokio-async --example early_returns --features hotpath
    #[test]
    fn test_early_returns_output() {
        let stdout = example("early_returns").stdout();

        assert_contains_all(
            &stdout,
            &[
                "early_returns::early_return",
                "early_returns::propagates_error",
                "early_returns::normal_path",
            ],
        );
    }

    // cargo run -p test-tokio-async --example main_empty --features hotpath
    #[test]
    fn test_main_empty_params() {
        let stdout = example("main_empty").stdout();

        assert_contains_all(
            &stdout,
            &["main_empty::example_function", "main_empty::main"],
        );
    }

    // cargo run -p test-tokio-async --example main_attrs_below --features hotpath
    #[test]
    fn test_main_keeps_attrs_below() {
        let stdout = example("main_attrs_below").json().stdout();

        assert_contains_all(&stdout, &["main_attrs_below::example_function"]);
    }

    // cargo run -p test-tokio-async --example main_percentiles --features hotpath
    #[test]
    fn test_main_percentiles_param() {
        let stdout = example("main_percentiles").stdout();

        assert_contains_all(
            &stdout,
            &[
                "main_percentiles::example_function",
                "P50",
                "P90",
                "P99",
                "Function",
            ],
        );
    }

    // cargo run -p test-tokio-async --example main_format --features hotpath
    #[test]
    fn test_main_format_param() {
        let stdout = example("main_format").stdout();

        assert_contains_all(
            &stdout,
            &[
                "main_format::example_function",
                "\"profiling_mode\"",
                "\"calls\"",
            ],
        );
    }

    // cargo run -p test-tokio-async --example main_percentiles_format --features hotpath
    #[test]
    fn test_main_percentiles_format_params() {
        let stdout = example("main_percentiles_format").stdout();

        assert_contains_all(
            &stdout,
            &[
                "main_percentiles_format::example_function",
                "\"profiling_mode\"",
                "\"p75\"",
                "\"p95\"",
            ],
        );
    }

    // cargo run -p test-all-features --example basic_all_features --all-features
    // hotpath-cpu is macOS/Linux only, so --all-features cannot build on Windows.
    #[cfg(not(windows))]
    #[test]
    fn test_all_features_output() {
        let output = Command::new("cargo")
            .args([
                "run",
                "-p",
                "test-all-features",
                "--example",
                "basic_all_features",
                "--all-features",
            ])
            .env("HOTPATH_REPORT", "functions-timing")
            .output()
            .expect("Failed to execute command");

        assert!(
            output.status.success(),
            "Process did not exit successfully.\n\nstderr:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );

        let stdout = String::from_utf8_lossy(&output.stdout);

        assert_contains_all(&stdout, &["i ran"]);
    }

    // cargo run -p test-tokio-async --example no_op_block
    #[test]
    fn test_no_op_block_output() {
        let output = Command::new("cargo")
            .args(["run", "-p", "test-tokio-async", "--example", "no_op_block"])
            .env("HOTPATH_REPORT", "functions-timing")
            .output()
            .expect("Failed to execute command");

        assert!(
            output.status.success(),
            "Process did not exit successfully.\n\nstderr:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );

        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("custom_block output"));
    }

    // cargo run -p test-tokio-async --example custom_guard --features hotpath
    #[test]
    fn test_custom_guard_output() {
        let output = example("custom_guard").output();

        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_contains_all(
            &stdout,
            &[
                "custom_guard::main",
                "custom_guard::sync_function",
                "custom_guard::async_function",
                "custom_block",
            ],
        );
    }

    // cargo run -p test-tokio-async --example measure_all_mod --features hotpath
    #[test]
    fn test_measure_all_mod_output() {
        let stdout = example("measure_all_mod").stdout();

        assert_contains_all(
            &stdout,
            &[
                "measured_module::sync_function_one",
                "measured_module::async_function_one",
                "measure_all_mod::main",
                "| measured_module::async_function_one | 50    |",
            ],
        );

        let not_expected_content = [
            "measured_module::sync_function_two",
            "measured_module::async_function_two",
        ];

        for not_expected in not_expected_content {
            assert!(
                !stdout.contains(not_expected),
                "Not expected:\n{not_expected}\n\nGot:\n{stdout}",
            );
        }
    }

    // cargo run -p test-tokio-async --example measure_all_impl --features hotpath
    #[test]
    fn test_measure_all_impl_output() {
        let stdout = example("measure_all_impl").stdout();

        assert_contains_all(
            &stdout,
            &[
                "Calculator::new",
                "Calculator::add",
                "Calculator::multiply",
                "Calculator::async_increment",
                "Calculator::async_decrement",
                "Calculator::get_value",
                "measure_all_impl::main",
            ],
        );
    }

    /// Report entries as sorted `(name, calls)` pairs.
    fn names_and_calls(args: &[&str]) -> Vec<(String, u64)> {
        let stdout = example("function_names")
            .env("HOTPATH_FUNCTIONS_LIMIT", "0")
            .args(args)
            .json()
            .stdout();
        let report = first_json_value(&stdout);
        let mut names: Vec<(String, u64)> = report["functions_timing"]["data"]
            .as_array()
            .expect("functions_timing section")
            .iter()
            .map(|e| {
                let name = e["name"].as_str().expect("entry name").to_string();
                (name, e["calls"].as_u64().expect("entry calls"))
            })
            .collect();
        names.sort();
        names
    }

    // Exact names, so a change in rustc's `type_name` output shows up on the
    // toolchains CI runs (1.89, stable, nightly).
    // cargo run -p test-tokio-async --example function_names --features hotpath
    #[test]
    fn test_function_names() {
        let mut expected: Vec<(String, u64)> = [
            (
                "<&function_names::Borrowed as function_names::Render>::render",
                1,
            ),
            (
                "<function_names::Gear as function_names::Render>::render",
                1,
            ),
            ("<function_names::Widget as core::fmt::Debug>::fmt", 2),
            ("<function_names::Widget as core::fmt::Display>::fmt", 1),
            (
                "function_names::elsewhere::<impl function_names::Widget>::remote",
                1,
            ),
            ("function_names::first_call", 1),
            ("function_names::free_fn", 1),
            ("function_names::Fresh::first", 1),
            ("function_names::Gear::turn", 1),
            ("function_names::main", 1),
            ("function_names::Other::overridden", 1),
            ("function_names::Widget::boxed", 1),
            ("function_names::Widget::by_mut", 1),
            ("function_names::Widget::by_ref", 1),
            ("function_names::Widget::by_ref_async", 1),
            ("function_names::Widget::explicit", 1),
            ("function_names::Widget::new", 1),
            ("function_names::Worker::run", 2),
            ("widget_labeled", 1),
        ]
        .into_iter()
        .map(|(name, calls)| (name.to_string(), calls))
        .collect();
        expected.sort();

        assert_eq!(names_and_calls(&[]), expected);
        // The generic method's instantiations called in the opposite order.
        assert_eq!(names_and_calls(&["rev"]), expected);
    }

    // cargo check -p test-tokio-async --example measure_all_impl_return_closure --features hotpath
    #[test]
    fn test_measure_all_impl_return_closure_compiles() {
        let output = Command::new("cargo")
            .args([
                "check",
                "-p",
                "test-tokio-async",
                "--example",
                "measure_all_impl_return_closure",
                "--features",
                "hotpath",
            ])
            .env("HOTPATH_REPORT", "functions-timing")
            .output()
            .expect("Failed to execute command");

        assert!(
            output.status.success(),
            "Process did not exit successfully.\n\nstderr:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    // cargo run -p test-tokio-async --example main_timeout --features hotpath
    #[test]
    fn test_main_timeout_output() {
        let stdout = example("main_timeout")
            .env("HOTPATH_SHUTDOWN_MS", "1000")
            .stdout();

        assert_contains_all(
            &stdout,
            &[
                "main_timeout::first_function",
                "main_timeout::second_function",
                "loop_block",
                "main_timeout::main",
            ],
        );
    }

    // cargo run -p test-tokio-async --example guard_timeout --features hotpath
    #[test]
    fn test_guard_timeout_output() {
        let stdout = example("guard_timeout").stdout();

        assert_contains_all(
            &stdout,
            &[
                "guard_timeout::first_function",
                "guard_timeout::second_function",
                "loop_block",
            ],
        );
    }

    // cargo run -p test-tokio-async --example guard_timeout_functions --features hotpath
    #[test]
    fn test_guard_timeout_functions_output() {
        let stdout = example("guard_timeout_functions").stdout();

        assert_contains_all(&stdout, &["guard_timeout_functions::looping_function"]);
    }

    // HOTPATH_EXCLUDE_WRAPPER=1 cargo run -p test-tokio-async --example basic --features hotpath
    #[test]
    fn test_exclude_wrapper_output() {
        let stdout = example("basic")
            .env("HOTPATH_EXCLUDE_WRAPPER", "1")
            .stdout();

        assert_contains_all(
            &stdout,
            &[
                "basic::sync_function",
                "basic::async_function",
                "custom_block",
            ],
        );

        assert!(
            !stdout.contains("\"name\":\"basic::main\""),
            "Wrapper function 'basic::main' should not be in data array when HOTPATH_EXCLUDE_WRAPPER=1\n\nGot:\n{stdout}"
        );
    }

    // HOTPATH_METRICS_PORT=6776 HOTPATH_METRICS_SERVER_OFF=true TEST_SLEEP_SECONDS=5 cargo run -p test-tokio-async --example basic --features hotpath
    #[test]
    fn test_disable_http_server() {
        use std::{thread::sleep, time::Duration};

        let _running = example("basic")
            .env("HOTPATH_METRICS_PORT", "6776")
            .env("HOTPATH_METRICS_SERVER_OFF", "true")
            .env("TEST_SLEEP_SECONDS", "5")
            .spawn();

        sleep(Duration::from_secs(2));

        let result = ureq::get("http://127.0.0.1:6776/functions_timing").call();

        assert!(
            result.is_err(),
            "HTTP request should have failed when HOTPATH_METRICS_SERVER_OFF=true"
        );
    }

    // GITHUB_ACTIONS=true HOTPATH_METRICS_PORT=6789 TEST_SLEEP_SECONDS=5 cargo run -p test-tokio-async --example basic --features hotpath
    #[test]
    fn test_http_server_off_on_github_actions() {
        use std::{thread::sleep, time::Duration};

        let _running = example("basic")
            .env_remove("HOTPATH_METRICS_SERVER_ON")
            .env("GITHUB_ACTIONS", "true")
            .env("HOTPATH_METRICS_PORT", "6789")
            .env("TEST_SLEEP_SECONDS", "5")
            .spawn();

        sleep(Duration::from_secs(2));

        let result = ureq::get("http://127.0.0.1:6789/functions_timing").call();

        assert!(
            result.is_err(),
            "HTTP request should have failed on GitHub Actions without HOTPATH_METRICS_SERVER_ON"
        );
    }

    // cargo run -p test-tokio-async --example functions_file_output --features hotpath
    #[test]
    fn test_functions_file_output() {
        use std::fs;
        use std::path::Path;

        let output_path = "tmp/functions_output_test.json";

        fs::create_dir_all("tmp").ok();
        if Path::new(output_path).exists() {
            fs::remove_file(output_path).ok();
        }

        example("functions_file_output").stdout();

        assert!(
            Path::new(output_path).exists(),
            "Output file was not created at {}",
            output_path
        );

        let file_content = fs::read_to_string(output_path).expect("Failed to read output file");

        assert_contains_all(
            &file_content,
            &[
                "functions_file_output::example_function",
                "\"profiling_mode\"",
                "\"calls\"",
            ],
        );

        fs::remove_file(output_path).ok();
    }

    // HOTPATH_OUTPUT_FORMAT=none cargo run -p test-tokio-async --example basic --features hotpath
    #[test]
    fn test_format_none_suppresses_output() {
        let stdout = example("basic")
            .env("HOTPATH_OUTPUT_FORMAT", "none")
            .stdout();

        assert!(
            stdout.contains("custom_block output"),
            "Application output should still be present.\nGot:\n{stdout}"
        );

        let not_expected = [
            "basic::sync_function",
            "basic::async_function",
            "profiling_mode",
            "percent_total",
        ];

        for not_exp in not_expected {
            assert!(
                !stdout.contains(not_exp),
                "Profiling output should be suppressed with HOTPATH_OUTPUT_FORMAT=none.\nFound: {not_exp}\nGot:\n{stdout}"
            );
        }
    }

    // HOTPATH_OUTPUT_PATH=tmp/env_override.json cargo run -p test-tokio-async --example functions_file_output --features hotpath
    #[test]
    fn test_hotpath_output_path_env_override() {
        use std::fs;
        use std::path::Path;

        let programmatic_path = "tmp/functions_output_test.json";
        let env_override_path = "tmp/env_override.json";

        fs::create_dir_all("tmp").ok();
        if Path::new(programmatic_path).exists() {
            fs::remove_file(programmatic_path).ok();
        }
        if Path::new(env_override_path).exists() {
            fs::remove_file(env_override_path).ok();
        }

        example("functions_file_output")
            .env("HOTPATH_OUTPUT_PATH", env_override_path)
            .stdout();

        assert!(
            Path::new(env_override_path).exists(),
            "Output file was not created at env override path {}",
            env_override_path
        );

        assert!(
            !Path::new(programmatic_path).exists(),
            "Output file should NOT be created at programmatic path {} when HOTPATH_OUTPUT_PATH is set",
            programmatic_path
        );

        fs::remove_file(env_override_path).ok();
    }

    // HOTPATH_OUTPUT_FORMAT=table HOTPATH_FOCUS=basic cargo run -p test-tokio-async --example basic --features hotpath
    #[test]
    fn test_focus_substring_filter() {
        let stdout = example("basic")
            .env("HOTPATH_OUTPUT_FORMAT", "table")
            .env("HOTPATH_FOCUS", "basic")
            .stdout();

        assert_contains_all(
            &stdout,
            &[
                "basic::sync_function",
                "basic::async_function",
                "basic::main",
            ],
        );

        assert!(
            !stdout.contains("| custom_block"),
            "custom_block should be filtered out by HOTPATH_FOCUS=basic\n\nGot:\n{stdout}"
        );
    }

    // HOTPATH_OUTPUT_FORMAT=table HOTPATH_FOCUS='/(custom)/' cargo run -p test-tokio-async --example basic --features hotpath
    #[test]
    fn test_focus_regex_filter() {
        let stdout = example("basic")
            .env("HOTPATH_OUTPUT_FORMAT", "table")
            .env("HOTPATH_FOCUS", "/(custom)/")
            .stdout();

        assert!(
            stdout.contains("| custom_block"),
            "Expected custom_block in profiling output\n\nGot:\n{stdout}",
        );

        assert!(
            stdout.contains("basic::main"),
            "Wrapper function basic::main should never be excluded by HOTPATH_FOCUS\n\nGot:\n{stdout}",
        );

        let not_expected = ["| basic::sync_function", "| basic::async_function"];

        for not_exp in not_expected {
            assert!(
                !stdout.contains(not_exp),
                "{not_exp} should be filtered out by HOTPATH_FOCUS=/(custom)/\n\nGot:\n{stdout}"
            );
        }
    }

    // cargo run -p test-tokio-async --example measure_label --features hotpath
    #[test]
    fn test_measure_label_output() {
        let stdout = example("measure_label").stdout();

        assert_contains_all(&stdout, &["| sync_labeled", "| async_labeled"]);

        let not_expected = [
            "measure_label::sync_function",
            "measure_label::async_function",
            "measure_label::sync_labeled",
            "measure_label::async_labeled",
        ];

        for not_exp in not_expected {
            assert!(
                !stdout.contains(not_exp),
                "Function name should be replaced by label. Found: {not_exp}\n\nGot:\n{stdout}"
            );
        }
    }

    // cargo run -p test-tokio-async --example early_returns --features hotpath
    #[test]
    fn test_report_footer_hint() {
        const HINT: &str = "Catch performance regressions in CI";
        // This repository has policy files, which hide the hint.
        let repo = std::env::temp_dir().join(format!("hotpath-footer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&repo);
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::create_dir_all(repo.join("hotpath")).unwrap();
        std::fs::write(repo.join("hotpath/config.toml"), "").unwrap();

        let run = |env: &[(&str, &str)]| {
            example("early_returns")
                .manifest_path(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.toml"))
                .current_dir(&repo)
                .env_remove("HOTPATH_DISABLE_HINTS")
                .env_remove("HOTPATH_API_TOKEN")
                .env_remove("HOTPATH_OUTPUT_FORMAT")
                .env_remove("HOTPATH_OUTPUT_PATH")
                .env_remove("HOTPATH_UPLOAD")
                .envs(env)
                .stdout()
        };

        let stdout = run(&[]);
        assert!(stdout.contains(HINT), "Expected hint\n\nGot:\n{stdout}");

        for env in [
            ("HOTPATH_DISABLE_HINTS", "1"),
            ("HOTPATH_API_TOKEN", "token"),
            ("HOTPATH_OUTPUT_FORMAT", "json"),
        ] {
            let stdout = run(&[env]);
            assert!(
                !stdout.contains(HINT),
                "Unexpected hint with {env:?}\n\nGot:\n{stdout}"
            );
        }

        // A name that only ends in `policy.toml` is not a policy file.
        std::fs::write(repo.join("hotpath/unrelatedpolicy.toml"), "").unwrap();
        let stdout = run(&[]);
        assert!(
            stdout.contains(HINT),
            "Expected hint with unrelatedpolicy.toml\n\nGot:\n{stdout}"
        );

        for file in ["policy.toml", "ci-policy.toml"] {
            let path = repo.join("hotpath").join(file);
            std::fs::write(&path, "").unwrap();
            let stdout = run(&[]);
            assert!(
                !stdout.contains(HINT),
                "Unexpected hint with {file}\n\nGot:\n{stdout}"
            );
            std::fs::remove_file(&path).unwrap();
        }
        let _ = std::fs::remove_dir_all(&repo);
    }
}
