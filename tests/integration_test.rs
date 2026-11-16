use anyhow::{anyhow, Context};
use rstest::{fixture, rstest};
use solatic::dimacs_parser;
use solatic::solver::Solver;
use solatic::LiteralChoice;
use solatic::SolverArgs;
use std::fs;
use std::sync::LazyLock;
use strum::IntoEnumIterator;

#[derive(Debug, Clone)]
pub struct TestConfig {
    pub is_verbose: bool,
    pub should_update_expect: bool,
    pub input_path: &'static str,
    pub expected_result_path: &'static str,
}

#[derive(Debug, PartialEq, Eq)]
enum ExpectStatus {
    Success,
    ParseFailure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CaptureVerbose {
    Yes,
    No,
}

static CONFIG: LazyLock<TestConfig> = LazyLock::new(|| TestConfig {
    is_verbose: std::env::var("VERBOSE").unwrap_or_default() == "1",
    should_update_expect: std::env::var("UPDATE_EXPECT").unwrap_or_default() == "1",
    input_path: "tests/fixtures/inputs",
    expected_result_path: "tests/fixtures/expected",
});

#[fixture]
fn config() -> &'static TestConfig {
    &CONFIG
}

#[rstest]
#[case::sat_3_vars("SAT-3-vars")]
#[case::unsat_4_2_bit_all_diff("UNSAT-4-2-bit-all-diff")]
#[case::unsat_5_2_bit_all_diff("UNSAT-5-2-bit-all-diff")]
#[case::unsat_8_3_bit_all_diff("UNSAT-8-3-bit-all-diff")]
#[case::unsat_9_3_bit_all_diff("UNSAT-9-8-bit-all-diff-one-hot")]
#[case::unsat_10_9_bit_all_diff("UNSAT-10-9-bit-all-diff-one-hot")]
fn test_all_cfg(config: &TestConfig, #[case] test_stem: &str) -> anyhow::Result<()> {
    for literal_choice in LiteralChoice::iter() {
        run_cfg(
            config,
            test_stem,
            test_stem,
            literal_choice,
            ExpectStatus::Success,
            CaptureVerbose::No,
        )?;
    }
    Ok(())
}

#[rstest]
#[case::sat_4_2_bit_mostly_all_diff("SAT-4-2-bit-mostly-all-diff")]
#[case::sat_10_9_mostly_bit_all_diff("SAT-10-9-bit-mostly-all-diff-one-hot")]
#[case::unsat_12_11_bit_all_one_hot("UNSAT-12-11-bit-all-diff-one-hot")]
fn test_false_cfg(config: &TestConfig, #[case] test_stem: &str) -> anyhow::Result<()> {
    run_cfg(
        config,
        test_stem,
        test_stem,
        LiteralChoice::False,
        ExpectStatus::Success,
        CaptureVerbose::No,
    )
}

#[rstest]
#[case::invalid_pre_header("invalid-pre-header")]
#[case::invalid_header_format("invalid-header-format")]
#[case::invalid_header("invalid-header")]
fn test_parse_failure_cfg(config: &TestConfig, #[case] test_stem: &str) -> anyhow::Result<()> {
    run_cfg(
        config,
        test_stem,
        test_stem,
        LiteralChoice::False,
        ExpectStatus::ParseFailure,
        CaptureVerbose::No,
    )
}

#[rstest]
#[case::sat_4_2_bit_mostly_all_diff("SAT-4-2-bit-mostly-all-diff")]
#[case::sat_10_9_mostly_bit_all_diff("SAT-10-9-bit-mostly-all-diff-one-hot")]
// too slow: UNSAT-12-11-bit-all-diff-one-hot
fn test_true_cfg(config: &TestConfig, #[case] test_stem: &str) -> anyhow::Result<()> {
    let true_stem = format!("{test_stem}-true");
    run_cfg(
        config,
        test_stem,
        &true_stem,
        LiteralChoice::True,
        ExpectStatus::Success,
        CaptureVerbose::No,
    )
}

#[rstest]
#[case::sat_4_2_bit_mostly_all_diff("SAT-4-2-bit-mostly-all-diff")]
#[case::sat_10_9_mostly_bit_all_diff("SAT-10-9-bit-mostly-all-diff-one-hot")]
#[case::unsat_12_11_bit_all_one_hot("UNSAT-12-11-bit-all-diff-one-hot")]
fn test_phase_cfg(config: &TestConfig, #[case] test_stem: &str) -> anyhow::Result<()> {
    run_cfg(
        config,
        test_stem,
        test_stem,
        LiteralChoice::Phase,
        ExpectStatus::Success,
        CaptureVerbose::No,
    )
}

#[rstest]
#[case::sat_4_2_bit_mostly_all_diff("SAT-4-2-bit-mostly-all-diff")]
#[case::sat_10_9_mostly_bit_all_diff("SAT-10-9-bit-mostly-all-diff-one-hot")]
fn test_anti_phase_cfg(config: &TestConfig, #[case] test_stem: &str) -> anyhow::Result<()> {
    let anti_phase_stem = format!("{test_stem}-true");
    run_cfg(
        config,
        test_stem,
        &anti_phase_stem,
        LiteralChoice::AntiPhase,
        ExpectStatus::Success,
        CaptureVerbose::No,
    )
}

#[rstest]
#[case::sat_anti_phase_test("SAT-anti-phase-test")]
fn test_anti_phase_test_cfg(config: &TestConfig, #[case] test_stem: &str) -> anyhow::Result<()> {
    run_cfg(
        config,
        test_stem,
        test_stem,
        LiteralChoice::AntiPhase,
        ExpectStatus::Success,
        CaptureVerbose::Yes,
    )
}

#[rstest]
#[case::sat_phase_test("SAT-phase-test")]
fn test_phase_test_cfg(config: &TestConfig, #[case] test_stem: &str) -> anyhow::Result<()> {
    run_cfg(
        config,
        test_stem,
        test_stem,
        LiteralChoice::Phase,
        ExpectStatus::Success,
        CaptureVerbose::Yes,
    )
}

fn expecting_parse_failure(
    solver_maybe: anyhow::Result<Solver>,
    expected_result_path: &str,
    test_path: &str,
) -> anyhow::Result<()> {
    if let Err(err) = solver_maybe {
        return compare_failure(expected_result_path, err);
    }
    Err(anyhow!("{}: expected parse failure", test_path))
}

#[derive(Default)]
struct TestInfo {
    test_path: String,
    input_cnf: String,
    expected_result_path: String,
    args: SolverArgs,
}

impl TestInfo {
    pub fn read(
        config: &TestConfig,
        test_stem: &str,
        expected_stem: &str,
        choose_literal: LiteralChoice,
        capture_verbose: CaptureVerbose,
    ) -> anyhow::Result<Self> {
        let mut ret = Self {
            test_path: format!("{}/{test_stem}.cnf", config.input_path),
            expected_result_path: format!("{}/{expected_stem}.expected", config.expected_result_path),
            ..Self::default()
        };
        ret.input_cnf = fs::read_to_string(&ret.test_path)?;
        ret.args = SolverArgs {
            choose_literal,
            verbose: (config.is_verbose || capture_verbose == CaptureVerbose::Yes),
        };
        if config.is_verbose {
            println!("CNF {}:", ret.expected_result_path);
            println!("{}", ret.input_cnf);
        }
        Ok(ret)
    }
}

fn run_cfg(
    config: &TestConfig,
    test_stem: &str,
    expected_stem: &str,
    choose_literal: LiteralChoice,
    expect_status: ExpectStatus,
    capture_verbose: CaptureVerbose,
) -> anyhow::Result<()> {
    let test_info = TestInfo::read(config, test_stem, expected_stem, choose_literal, capture_verbose)?;
    let mut verbose_out: Vec<u8> = Vec::new();
    let mut solver_maybe = dimacs_parser::from_reader(
        &test_info.args,
        test_info.input_cnf.as_bytes(),
        Box::new(&mut verbose_out),
    );
    if expect_status == ExpectStatus::ParseFailure {
        return expecting_parse_failure(solver_maybe, &test_info.expected_result_path, &test_info.test_path);
    }
    match solver_maybe.as_mut() {
        Err(err) => Err(anyhow!("{}: failed to parse DIMACS: {}", test_info.test_path, err))?,
        Ok(solver) => {
            let mut result_buffer: Vec<u8> = Vec::new();
            solver.solve_and_write(&mut result_buffer)?;
            drop(solver_maybe);
            // println!("Result buffer after solve_and_write:\n{}", String::from_utf8_lossy(&result_buffer));
            if let CaptureVerbose::Yes = capture_verbose {
                result_buffer.extend(&verbose_out);
                // println!("Result buffer after extending with verbose output:\n{}", String::from_utf8_lossy(&result_buffer));
            }

            test_solver(config, test_stem, &test_info.expected_result_path, &result_buffer)?;
        }
    }
    Ok(())
}

fn compare_failure(expected_result_path: &str, err: anyhow::Error) -> anyhow::Result<()> {
    let expected_str = std::fs::read_to_string(expected_result_path)
        .with_context(|| format!("While opening {expected_result_path}:"))?;
    let expected_str = expected_str.trim();
    if expected_str != format!("{err}") {
        return Err(anyhow!("Expected failure {expected_str:?} got {err:?}"));
    }
    Ok(())
}

fn test_solver(
    config: &TestConfig,
    test_stem: &str,
    expected_result_path: &str,
    result_buffer: &[u8],
) -> anyhow::Result<()> {
    if config.is_verbose {
        println!("{}", String::from_utf8_lossy(result_buffer));
    }
    if config.should_update_expect {
        std::fs::write(expected_result_path, result_buffer)?;
    } else {
        let expected_str = std::fs::read_to_string(expected_result_path)
            .with_context(|| format!("While opening {expected_result_path}:"))?;
        if expected_str.as_bytes() != result_buffer {
            // eprintln!("{test_stem}: mismatch expected results: expected_str={expected_str:?} result_buffer={:?}", String::from_utf8_lossy(result_buffer));
            return Err(anyhow!("{test_stem}: mismatch expected results"));
        }
    }

    Ok(())
}
