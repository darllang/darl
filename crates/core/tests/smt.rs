//! Deferred constraints as residuals and SMT-LIB 2 queries: their
//! variables, the assumptions declared types give, and the reasons a
//! residual or a query is refused.

use darl_core::schema::Expr;
use darl_core::sema::{CheckOutcome, Condition, Residual, Variable, check, residual_query};
use darl_core::syntax::{parse, parse_predicate, parse_schema, print_expr};
use darl_core::value::{Format, Source, SourceMap};

// ========================================================================
// Helpers
// ========================================================================

fn run(schema: &str, config: &str) -> CheckOutcome {
    let mut sources = SourceMap::new();
    let schema_id = sources.add(Source::new("s.schema.darl", Format::Darl, schema));
    let schema = parse_schema(schema_id, schema).expect("schema parses");
    let config_id = sources.add(Source::new("c.darl", Format::Darl, config));
    let value = parse(config_id, config)
        .expect("config parses")
        .into_value();
    check(&value, &schema)
}

/// The script of each deferred `where` clause, or why it has none.
fn queries(schema: &str, config: &str) -> Vec<Result<String, String>> {
    run(schema, config)
        .contracts
        .into_iter()
        .filter(|contract| matches!(contract.condition, Condition::Predicate(_)))
        .map(|contract| {
            let residual = contract.residual.expect("a `where` clause has a residual");
            residual
                .and_then(|residual| residual_query(&residual))
                .map(|query| query.script())
        })
        .collect()
}

fn script(body: &str) -> String {
    format!("(set-option :produce-models true)\n(set-logic ALL)\n{body}(check-sat)\n")
}

// ========================================================================
// Tests
// ========================================================================

#[test]
fn test_query_assumes_the_other_clauses_on_a_hole() {
    let schema = "max: Int = ${MAX} where it >= 1\nreplicas: Int where 1 <= it <= max\n";
    let own = script(
        "(declare-const |MAX| Int)\n\
         (assert (not (>= |MAX| 1)))\n",
    );
    let replicas = script(
        "(declare-const |MAX| Int)\n\
         (assert (>= |MAX| 1))\n\
         (assert (not (<= 6 |MAX|)))\n",
    );
    assert_eq!(queries(schema, "replicas = 6\n"), [Ok(own), Ok(replicas)]);
}

#[test]
fn test_query_reads_holes_by_the_type_they_sit_in() {
    let schema = "\
type Mode = enum { fast, safe }
timeout: Duration where it <= 2m
mode: Mode where it != \"safe\" || limit > 100
limit: Int
";
    let config = "timeout = ${T}\nmode = ${MODE}\nlimit = 5\n";
    let timeout = script(
        "(declare-const |T| Int)\n\
         (assert (>= |T| 0))\n\
         (assert (not (<= |T| 120000000000)))\n",
    );
    let mode = script(
        "(declare-const |MODE| String)\n\
         (assert (or (= |MODE| \"fast\") (= |MODE| \"safe\")))\n\
         (assert (not (not (= |MODE| \"safe\"))))\n",
    );
    assert_eq!(queries(schema, config), [Ok(timeout), Ok(mode)]);
}

#[test]
fn test_query_keeps_truncating_division_and_exact_decimals() {
    let schema = "step: Int where it % -3 == 1\nratio: Decimal where it < 0.75\n";
    let step = script(
        "(declare-const |S| Int)\n\
         (assert (not (= (- |S| (* (- 3) (- (ite (>= |S| 0) (div |S| 3) (- (div (- |S|) 3)))))) 1)))\n",
    );
    let ratio = script(
        "(declare-const |R| Real)\n\
         (assert (not (< |R| 0.75)))\n",
    );
    assert_eq!(
        queries(schema, "step = ${S}\nratio = ${R}\n"),
        [Ok(step), Ok(ratio)]
    );
}

#[test]
fn test_query_is_refused_rather_than_approximated() {
    let schema = "\
gpus: Int = ${GPUS}
workers: Int where it % gpus == 0
url: String where len(it) > 3
when: Date where it != \"2026-01-01\"
";
    let reasons: Vec<String> = queries(
        schema,
        "workers = 16\nurl = \"http://${HOST}\"\nwhen = ${D}\n",
    )
    .into_iter()
    .map(|query| query.expect_err("refused"))
    .collect();
    assert_eq!(
        reasons,
        [
            "`%` needs a divisor known before binding",
            "it reads a value built from HOST, such as a template",
            "`Date` has no residual form",
        ]
    );
}

#[test]
fn test_residual_prints_and_reads_back_without_the_schema() {
    let schema = "\
type Mode = enum { fast, safe }
max: Int = ${MAX} where it >= 1
replicas: Int where 1 <= it <= max
timeout: Duration where it <= 2m
mode: Mode where it != \"safe\" || limit > 100
limit: Int
";
    let config = "replicas = 6\ntimeout = ${T}\nmode = ${MODE}\nlimit = 5\n";
    let mut sources = SourceMap::new();
    let id = sources.add(Source::new("r", Format::Darl, ""));
    let read_back =
        |expr: &Expr| parse_predicate(id, &print_expr(expr)).expect("a residual parses");
    let residuals: Vec<Residual> = run(schema, config)
        .contracts
        .into_iter()
        .filter_map(|contract| contract.residual?.ok())
        .collect();
    let printed: Vec<String> = residuals
        .iter()
        .map(|residual| print_expr(&residual.condition))
        .collect();
    assert_eq!(
        printed,
        ["v1 >= 1", "6 <= v1", "v1 <= 2m", "v1 != \"safe\""]
    );
    for residual in &residuals {
        let reread = Residual {
            condition: read_back(&residual.condition),
            variables: residual
                .variables
                .iter()
                .map(|variable| Variable {
                    constraints: variable.constraints.iter().map(read_back).collect(),
                    ..variable.clone()
                })
                .collect(),
        };
        assert_eq!(
            residual_query(&reread).map(|query| query.script()),
            residual_query(residual).map(|query| query.script()),
            "{}",
            print_expr(&residual.condition)
        );
    }
}
