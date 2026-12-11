//! The `darl` binary, run on the examples.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

// ========================================================================
// Constants
// ========================================================================

const BINARY: &str = env!("CARGO_BIN_EXE_darl");
const EXAMPLE_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/training");
const SERVICE_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/service");
const CORPUS_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/corpus");
const SCHEMA: &str = "training.schema.darl";

// ========================================================================
// Helpers
// ========================================================================

fn example(name: &str) -> PathBuf {
    PathBuf::from(EXAMPLE_DIR).join(name)
}

fn darl(args: &[&str]) -> Output {
    Command::new(BINARY)
        .args(args)
        .output()
        .expect("binary runs")
}

fn check(config: &str, extra: &[&str]) -> Output {
    let config = example(config);
    let schema = example(SCHEMA);
    let mut args = vec![
        "check-config",
        config.to_str().unwrap(),
        "--schema",
        schema.to_str().unwrap(),
    ];
    args.extend_from_slice(extra);
    darl(&args)
}

/// A fresh, empty directory for one test, removed again when dropped.
struct ScratchDir(PathBuf);

impl ScratchDir {
    fn new(test: &str) -> Self {
        let path = std::env::temp_dir().join(format!("darl-{}-{test}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn convert(input: &str, out: &Path, extra: &[&str]) -> Output {
    let input = example(input);
    let mut args = vec![
        "convert",
        input.to_str().unwrap(),
        "-o",
        out.to_str().unwrap(),
    ];
    args.extend_from_slice(extra);
    darl(&args)
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

// ========================================================================
// Tests
// ========================================================================

#[test]
fn test_check_passes_valid_configs() {
    let output = check("valid.json", &[]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(stderr(&output).contains("ok: no errors"));
    let darl_config = example("valid.darl");
    let output = darl(&["check-config", darl_config.to_str().unwrap()]);
    assert!(
        output.status.success(),
        "the `#:schema` line is used: {}",
        stderr(&output)
    );
}

#[test]
fn test_check_reads_toml_with_native_and_string_typed_values() {
    let output = check("valid.toml", &[]);
    assert!(output.status.success(), "{}", stderr(&output));
}

#[test]
fn test_check_reports_problems_with_locations() {
    let output = check("broken.json", &[]);
    assert!(!output.status.success());
    let text = stderr(&output);
    for code in ["DRL2001", "DRL2003", "DRL2004", "DRL2005", "DRL2009"] {
        assert!(text.contains(code), "missing {code} in:\n{text}");
    }
    assert!(
        text.contains("broken.json:3:"),
        "points at the parallelism line:\n{text}"
    );
    assert!(text.contains("error: 6 problems found"), "{text}");
}

#[test]
fn test_check_prints_json_lines() {
    let output = check("broken.json", &["--format", "json"]);
    assert!(!output.status.success());
    let lines: Vec<Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).expect("each line is JSON"))
        .collect();
    assert_eq!(lines.len(), 6);
    let world_size = lines
        .iter()
        .find(|d| d["message"].as_str().unwrap().contains("world_size"))
        .expect("world_size violation");
    assert_eq!(world_size["code"], "DRL2001");
    assert_eq!(world_size["labels"][0]["line"], 3);
}

#[test]
fn test_check_binds_holes_from_flags_and_files() {
    let dir = ScratchDir::new("params");
    let schema = dir.file("s.darl");
    fs::write(
        &schema,
        "gpus: Int = ${GPUS}\nworld_size: Int where it <= gpus\n",
    )
    .unwrap();
    let config = dir.file("c.json");
    fs::write(&config, r#"{ "world_size": 8 }"#).unwrap();
    let params = dir.file("p.toml");
    fs::write(&params, "GPUS = 4\n").unwrap();
    let run = |extra: &[&str]| {
        let mut args = vec![
            "check-config",
            config.to_str().unwrap(),
            "--schema",
            schema.to_str().unwrap(),
        ];
        args.extend_from_slice(extra);
        darl(&args)
    };
    let output = run(&["--bind", "GPUS=8"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let output = run(&["--bind-file", params.to_str().unwrap()]);
    assert!(stderr(&output).contains("DRL2001"), "{}", stderr(&output));
    let output = run(&["--bind", "GPUS=8", "--bind-file", params.to_str().unwrap()]);
    assert!(output.status.success(), "flags win: {}", stderr(&output));
    let output = run(&["--bind", "GPUS=many"]);
    let text = stderr(&output);
    assert!(
        text.contains("DRL2002") && text.contains("--bind"),
        "{text}"
    );
    assert!(text.contains("`gpus`: expected Int"), "{text}");
    let output = run(&["--bind", "GPSU=8"]);
    let text = stderr(&output);
    assert!(
        text.contains("DRL5002") && text.contains("did you mean `GPUS`?"),
        "{text}"
    );
}

#[test]
fn test_check_binds_holes_and_checks_their_values() {
    let dir = ScratchDir::new("holes");
    let schema = dir.file("s.darl");
    fs::write(&schema, "port: Int where 1 <= it <= 65535\nurl: String\n").unwrap();
    let config = dir.file("c.darl");
    fs::write(
        &config,
        "port = ${PORT}\nurl = \"http://localhost:${root.port}\"\n",
    )
    .unwrap();
    let run = |port: &str| {
        let binding = format!("PORT={port}");
        darl(&[
            "check-config",
            config.to_str().unwrap(),
            "--schema",
            schema.to_str().unwrap(),
            "--bind",
            &binding,
        ])
    };
    let output = run("8080");
    assert!(output.status.success(), "{}", stderr(&output));
    let text = stderr(&run("70000"));
    assert!(
        text.contains("DRL2001") && text.contains("--bind"),
        "{text}"
    );
}

#[test]
fn test_check_defers_constraints_on_unbound_values() {
    let dir = ScratchDir::new("contracts");
    let schema = dir.file("s.darl");
    let schema_text = "gpus: Int = ${GPUS}\nworld_size: Int where it <= gpus\nport: Int\n";
    fs::write(&schema, schema_text).unwrap();
    let config = dir.file("c.darl");
    fs::write(&config, "world_size = 8\nport = ${PORT}\n").unwrap();
    let contracts = dir.file("contracts.json");
    let output = darl(&[
        "check-config",
        config.to_str().unwrap(),
        "--schema",
        schema.to_str().unwrap(),
        "--contracts",
        contracts.to_str().unwrap(),
    ]);
    let text = stderr(&output);
    assert!(output.status.success(), "{text}");
    assert!(text.contains("DRL5001"), "{text}");
    assert!(text.contains("0 constraints proved, 3 deferred"), "{text}");
    let written: Value = serde_json::from_str(&fs::read_to_string(&contracts).unwrap()).unwrap();
    let world_size = written
        .as_array()
        .unwrap()
        .iter()
        .find(|contract| contract["path"] == "world_size")
        .expect("the world_size clause is deferred");
    assert_eq!(world_size["condition"]["where"], "it <= gpus");
    assert_eq!(world_size["needs"], serde_json::json!(["GPUS"]));
    assert_eq!(world_size["values"]["it"], 8);
    // The residual has the known value written in and the hole as a
    // variable, so a prover needs neither the schema nor the config.
    assert_eq!(world_size["residual"]["condition"], "8 <= v1");
    assert_eq!(
        world_size["residual"]["variables"],
        serde_json::json!([{"name": "v1", "hole": "GPUS", "kind": "Int", "constraints": []}])
    );
}

#[test]
fn test_check_merges_files_and_set_flags_in_order() {
    let dir = ScratchDir::new("layers");
    let schema = dir.file("s.darl");
    let schema_text = "server {\n  port: Int where it > 1000\n  tags: [String]\n}\nurl: String\n";
    fs::write(&schema, schema_text).unwrap();
    let base = dir.file("base.json");
    let base_json = r#"{ "server": { "port": 8080, "tags": ["a"] }, "url": "x" }"#;
    fs::write(&base, base_json).unwrap();
    let prod = dir.file("prod.darl");
    fs::write(
        &prod,
        "server { port = 80 }\nurl = \"${db.host}:${root.server.port}\"\n",
    )
    .unwrap();
    let run = |extra: &[&str]| {
        let mut args = vec![
            "check-config",
            base.to_str().unwrap(),
            prod.to_str().unwrap(),
            "--schema",
            schema.to_str().unwrap(),
            "--bind",
            "db.host=10.0.0.1",
        ];
        args.extend_from_slice(extra);
        darl(&args)
    };
    let text = stderr(&run(&[]));
    assert!(
        text.contains("DRL2001") && text.contains("prod.darl"),
        "{text}"
    );
    let output = run(&["--set", "server.port=9000"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let text = stderr(&run(&["--set", "server.tags=[1]"]));
    assert!(
        text.contains("DRL2002") && text.contains("--set server.tags"),
        "{text}"
    );
}

#[test]
fn test_check_binds_holes_written_in_schema_defaults() {
    let dir = ScratchDir::new("default-holes");
    let schema = dir.file("s.darl");
    fs::write(&schema, "port: Int = ${PORT}\nname: String\n").unwrap();
    let config = dir.file("c.json");
    fs::write(&config, r#"{ "name": "api" }"#).unwrap();
    let output = darl(&[
        "check-config",
        config.to_str().unwrap(),
        "--schema",
        schema.to_str().unwrap(),
        "--bind",
        "PORT=8080",
    ]);
    let text = stderr(&output);
    assert!(output.status.success(), "{text}");
    assert!(
        !text.contains("DRL5001"),
        "the bound hole is not deferred: {text}"
    );
    let output = darl(&[
        "check-config",
        config.to_str().unwrap(),
        "--schema",
        schema.to_str().unwrap(),
        "--bind",
        "PORT=abc",
    ]);
    assert!(!output.status.success(), "the bound value is checked");
    assert!(stderr(&output).contains("`port`"), "{}", stderr(&output));
}

#[test]
fn test_check_lets_references_read_schema_defaults() {
    let dir = ScratchDir::new("defaults");
    let schema = dir.file("s.darl");
    let schema_text = "port: Int = 8080\nurl: String where it == \"http://h:8080\"\n";
    fs::write(&schema, schema_text).unwrap();
    let config = dir.file("c.darl");
    fs::write(&config, "url = \"http://h:${root.port}\"\n").unwrap();
    let output = darl(&[
        "check-config",
        config.to_str().unwrap(),
        "--schema",
        schema.to_str().unwrap(),
    ]);
    assert!(output.status.success(), "{}", stderr(&output));
}

#[test]
fn test_check_reads_claimed_environment_variables() {
    let dir = ScratchDir::new("env");
    let schema = dir.file("s.darl");
    let schema_text = "port: Int @env(\"DARL_TEST_PORT\") where it > 1000\nworker {\n  env_prefix \"DARL_TEST_W_\"\n  debug: Bool = false\n}\n";
    fs::write(&schema, schema_text).unwrap();
    let config = dir.file("c.json");
    fs::write(&config, r#"{ "port": 8080 }"#).unwrap();
    let run = |variables: &[(&str, &str)]| {
        Command::new(BINARY)
            .args([
                "check-config",
                config.to_str().unwrap(),
                "--schema",
                schema.to_str().unwrap(),
                "--env",
            ])
            .envs(variables.iter().copied())
            .output()
            .expect("binary runs")
    };
    let output = run(&[("DARL_TEST_PORT", "9000"), ("DARL_TEST_W_DEBUG", "1")]);
    assert!(output.status.success(), "{}", stderr(&output));
    let text = stderr(&run(&[("DARL_TEST_PORT", "80")]));
    assert!(
        text.contains("DRL2001") && text.contains("environment"),
        "{text}"
    );
    let text = stderr(&run(&[("DARL_TEST_W_DEBUGG", "1")]));
    assert!(
        text.contains("DRL1402") && text.contains("DARL_TEST_W_DEBUG"),
        "{text}"
    );
}

#[test]
fn test_check_lets_references_read_defaults_inside_unions() {
    let dir = ScratchDir::new("union-defaults");
    let schema = dir.file("s.darl");
    let schema_text = "type Unix = { path: String }\ntype Tcp = { port: Int = 80 }\nlisten: Unix | Tcp\nurl: String where it == \"h:80\"\n";
    fs::write(&schema, schema_text).unwrap();
    let config = dir.file("c.darl");
    fs::write(&config, "listen {}\nurl = \"h:${root.listen.port}\"\n").unwrap();
    let output = darl(&[
        "check-config",
        config.to_str().unwrap(),
        "--schema",
        schema.to_str().unwrap(),
    ]);
    assert!(output.status.success(), "{}", stderr(&output));
}

#[test]
fn test_check_reads_a_hole_through_a_sibling_field() {
    let dir = ScratchDir::new("sibling-holes");
    let schema = dir.file("s.darl");
    let schema_text = "gpus: Int = ${GPUS} where it >= 1\nrank: Int where 0 <= it < gpus\n";
    fs::write(&schema, schema_text).unwrap();
    let config = dir.file("c.json");
    fs::write(&config, r#"{ "rank": 3 }"#).unwrap();
    let run = |extra: &[&str]| {
        let mut args = vec![
            "check-config",
            config.to_str().unwrap(),
            "--schema",
            schema.to_str().unwrap(),
        ];
        args.extend_from_slice(extra);
        stderr(&darl(&args))
    };
    let text = run(&[]);
    assert!(text.contains("0 constraints proved, 3 deferred"), "{text}");
    let text = run(&["--bind", "GPUS=4"]);
    assert!(text.contains("2 constraints proved"), "{text}");
    let text = run(&["--bind", "GPUS=2"]);
    assert!(text.contains("DRL2001"), "{text}");
}

#[test]
fn test_check_runs_the_service_example_with_and_without_bindings() {
    let file = |name: &str| PathBuf::from(SERVICE_DIR).join(name);
    let (base, prod, schema) = (
        file("base.json"),
        file("prod.darl"),
        file("service.schema.darl"),
    );
    let args = [
        "check-config",
        base.to_str().unwrap(),
        prod.to_str().unwrap(),
        "--schema",
        schema.to_str().unwrap(),
    ];
    let output = darl(&args);
    let text = stderr(&output);
    assert!(output.status.success(), "{text}");
    assert!(text.contains("4 deferred"), "{text}");
    let output = Command::new(BINARY)
        .args(args)
        .args([
            "--env",
            "--bind",
            "REPLICAS_MAX=8",
            "--bind",
            "PUBLIC_HOST=api.example.com",
        ])
        .env("SERVICE_PORT", "443")
        .output()
        .expect("binary runs");
    let text = stderr(&output);
    assert!(output.status.success(), "{text}");
    assert!(
        text.contains("6 constraints proved") && !text.contains("deferred"),
        "{text}"
    );
    let output = Command::new(BINARY)
        .args(args)
        .args(["--env", "--bind", "replicas_max=4"])
        .env("SERVICE_DB_POOL", "500")
        .output()
        .expect("binary runs");
    let text = stderr(&output);
    for problem in ["`replicas`", "`database.pool`"] {
        assert!(text.contains(problem), "{problem} is reported:\n{text}");
    }
}

#[test]
fn test_check_applies_a_files_own_types_with_or_without_a_schema() {
    let dir = ScratchDir::new("inline-types");
    let config = dir.file("c.darl");
    let text = "type Port = Int where 1 <= it <= 65535\ngpus = ${GPUS}\nport: Port = 8080\nworkers: Int = 8 where it <= gpus\nname = \"api\"\n";
    fs::write(&config, text).unwrap();
    let schema = dir.file("s.darl");
    fs::write(
        &schema,
        "gpus: Int\nport: Int\nworkers: Int\nname: String\n",
    )
    .unwrap();
    let own = darl(&["check-config", config.to_str().unwrap()]);
    let text = stderr(&own);
    assert!(
        text.contains("DRL5001"),
        "alone, `gpus` waits for its binding: {text}"
    );
    let both = |gpus: &str| {
        let binding = format!("GPUS={gpus}");
        let output = darl(&[
            "check-config",
            config.to_str().unwrap(),
            "--schema",
            schema.to_str().unwrap(),
            "--bind",
            &binding,
        ]);
        stderr(&output)
    };
    let text = both("16");
    assert!(
        text.contains("ok: no errors") && !text.contains("DRL5002"),
        "{text}"
    );
    assert!(
        both("4").contains("DRL2001"),
        "the file's own constraint applies"
    );
}

#[test]
fn test_check_reads_a_list_document_against_the_type_it_is_given() {
    let dir = ScratchDir::new("document-type");
    let schema = dir.file("users.schema.darl");
    fs::write(
        &schema,
        "type User = {\n  id: Int where it >= 1\n  name: String\n}\nlimit: Int = 10\n",
    )
    .unwrap();
    let config = dir.file("users.darl");
    let text = "#:schema ./users.schema.darl\n\n[\n  { id = 1, name = \"alice\" }\n  { id = 0, name = \"bob\" }\n]\n";
    fs::write(&config, text).unwrap();
    let with_type = |ty: &str| {
        stderr(&darl(&[
            "check-config",
            config.to_str().unwrap(),
            "--type",
            ty,
        ]))
    };
    let text = with_type("[User]");
    assert!(
        text.contains("`[1].id`: constraint violated") && !text.contains("`[0]"),
        "{text}"
    );
    // A top-level default is checked against its own field, not the given type.
    assert!(!text.contains("DRL2110"), "{text}");
    assert!(with_type("[User] where len(it) <= 1").contains("violates a constraint"));
    assert!(with_type("[Usr]").contains("DRL2101"));
    let without = stderr(&darl(&["check-config", config.to_str().unwrap()]));
    assert!(
        without.contains("expected an object, found a list"),
        "the top-level fields describe an object: {without}"
    );
}

#[test]
fn test_check_fails_clearly_without_a_schema() {
    let config = example("valid.json");
    let output = darl(&["check-config", config.to_str().unwrap()]);
    assert!(!output.status.success());
    assert!(stderr(&output).contains("no schema"), "{}", stderr(&output));
}

#[test]
fn test_convert_types_strings_by_the_schema_and_checks_again() {
    let scratch = ScratchDir::new("typed");
    let out = scratch.file("training.darl");
    let schema = example(SCHEMA);
    let output = convert("valid.json", &out, &["--schema", schema.to_str().unwrap()]);
    assert!(output.status.success(), "{}", stderr(&output));
    let text = fs::read_to_string(&out).unwrap();
    assert!(text.starts_with("#:darl 0.1\n#:schema "), "{text}");
    assert!(
        text.contains("checkpoint_every = 30m\n"),
        "typed literal: {text}"
    );
    assert!(!text.contains("precision"), "defaults stay out: {text}");
    let checked = darl(&["check-config", out.to_str().unwrap()]);
    assert!(checked.status.success(), "{}", stderr(&checked));
}

#[test]
fn test_convert_round_trips_the_corpus_and_reaches_a_fixed_point() {
    let dir = ScratchDir::new("corpus");
    let mut inputs: Vec<PathBuf> = fs::read_dir(CORPUS_DIR)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    inputs.sort();
    assert!(!inputs.is_empty(), "the corpus has files");
    for input in inputs {
        let name = input.file_name().unwrap().to_string_lossy().into_owned();
        let first = dir.file(&format!("{name}.darl"));
        let second = dir.file(&format!("{name}.again.darl"));
        for (from, to) in [(&input, &first), (&first, &second)] {
            let output = darl(&[
                "convert",
                from.to_str().unwrap(),
                "-o",
                to.to_str().unwrap(),
            ]);
            assert!(output.status.success(), "{name}: {}", stderr(&output));
        }
        assert_eq!(
            fs::read_to_string(&first).unwrap(),
            fs::read_to_string(&second).unwrap(),
            "{name}: converting the Darl output again changes it"
        );
    }
}

#[test]
fn test_infer_schema_infers_a_schema_its_samples_pass() {
    let dir = ScratchDir::new("infer");
    let schema_file = dir.file("inferred.schema.darl");
    let samples = [example("valid.json"), example("valid.toml")];
    let mut args = vec!["infer-schema"];
    args.extend(samples.iter().map(|path| path.to_str().unwrap()));
    args.extend(["-o", schema_file.to_str().unwrap()]);
    let output = darl(&args);
    assert!(output.status.success(), "{}", stderr(&output));
    let text = fs::read_to_string(&schema_file).unwrap();
    assert!(
        text.starts_with("#:darl 0.1\n# Inferred by `darl infer-schema` from 2 file(s)"),
        "{text}"
    );
    assert!(
        text.contains("world_size: Int") && text.contains("name: String"),
        "{text}"
    );
    for sample in &samples {
        let output = darl(&[
            "check-config",
            sample.to_str().unwrap(),
            "--schema",
            schema_file.to_str().unwrap(),
        ]);
        assert!(output.status.success(), "{}", stderr(&output));
    }
    let again = darl(&args);
    assert!(
        !again.status.success(),
        "an existing schema file needs `--force`"
    );
}

#[test]
fn test_template_mode_reads_holes_in_json_and_toml_strings() {
    let dir = ScratchDir::new("template");
    let schema = dir.file("s.darl");
    fs::write(&schema, "port: Int where it > 1000\nurl: String\n").unwrap();
    let json = dir.file("c.json");
    fs::write(
        &json,
        r#"{ "port": "${PORT}", "url": "http://h:${root.port}" }"#,
    )
    .unwrap();
    let toml = dir.file("c.toml");
    fs::write(
        &toml,
        "port = \"${PORT}\"\nurl = \"http://h:${root.port}\"\n",
    )
    .unwrap();
    for config in [&json, &toml] {
        let check = |extra: &[&str]| {
            let mut args = vec![
                "check-config",
                config.to_str().unwrap(),
                "--schema",
                schema.to_str().unwrap(),
            ];
            args.extend_from_slice(extra);
            darl(&args)
        };
        let output = check(&["--template", "--bind", "PORT=8080"]);
        assert!(output.status.success(), "{}", stderr(&output));
        let output = check(&[]);
        assert!(
            stderr(&output).contains("DRL2002"),
            "without --template, holes are strings"
        );
    }
    let converted = dir.file("c.darl");
    let output = darl(&[
        "convert",
        json.to_str().unwrap(),
        "--template",
        "-o",
        converted.to_str().unwrap(),
    ]);
    assert!(output.status.success(), "{}", stderr(&output));
    let text = fs::read_to_string(&converted).unwrap();
    assert!(text.contains("port = ${PORT}"), "{text}");
}

#[test]
fn test_kdl_shapes_follow_the_schema_when_there_is_one() {
    let dir = ScratchDir::new("kdl");
    let schema = dir.file("s.darl");
    fs::write(
        &schema,
        "tags: [String]\ndebug: Bool = false\nserver: [{ host: String }]\n",
    )
    .unwrap();
    let config = dir.file("c.kdl");
    fs::write(
        &config,
        "tags \"web\"\ndebug\nserver host=\"a\"\nserver host=\"b\"\n",
    )
    .unwrap();
    let output = darl(&[
        "check-config",
        config.to_str().unwrap(),
        "--schema",
        schema.to_str().unwrap(),
    ]);
    assert!(output.status.success(), "{}", stderr(&output));
    let converted = dir.file("c.darl");
    let output = darl(&[
        "convert",
        config.to_str().unwrap(),
        "--schema",
        schema.to_str().unwrap(),
        "-o",
        converted.to_str().unwrap(),
    ]);
    assert!(output.status.success(), "{}", stderr(&output));
    let text = fs::read_to_string(&converted).unwrap();
    assert!(
        text.contains("tags = [\"web\"]") && text.contains("debug = true"),
        "{text}"
    );
    let output = darl(&["convert", config.to_str().unwrap(), "-o", "-"]);
    assert!(
        stderr(&output).contains("DRL1607"),
        "without a schema, repeats are an error"
    );
}

#[test]
fn test_yaml_streams_convert_one_file_per_document_with_split() {
    let dir = ScratchDir::new("yaml-split");
    let stream = dir.file("app.yaml");
    fs::write(&stream, "kind: Pod\nname: a\n---\nkind: Service\nname: b\n").unwrap();
    let output = darl(&["convert", stream.to_str().unwrap(), "-o", "-"]);
    assert!(stderr(&output).contains("DRL1315"), "{}", stderr(&output));
    let output = darl(&["convert", stream.to_str().unwrap(), "--split"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let second = fs::read_to_string(dir.file("app.2.darl")).unwrap();
    assert!(second.contains("kind = \"Service\""), "{second}");
    let again = darl(&["convert", stream.to_str().unwrap(), "--split"]);
    assert!(!again.status.success(), "existing outputs need `--force`");
}

#[test]
fn test_convert_keeps_comments_from_toml_yaml_and_kdl() {
    let dir = ScratchDir::new("comments");
    let cases = [
        (
            "c.toml",
            "# Settings.\ntitle = \"x\"  # shown\n[server]\n# Every interface.\nhost = \"0.0.0.0\"\n",
        ),
        (
            "c.kdl",
            "// Settings.\ntitle \"x\" // shown\nserver {\n  // Every interface.\n  host \"0.0.0.0\"\n}\n",
        ),
    ];
    for (name, text) in cases {
        let input = dir.file(name);
        fs::write(&input, text).unwrap();
        let output = darl(&["convert", input.to_str().unwrap(), "-o", "-"]);
        assert!(output.status.success(), "{name}: {}", stderr(&output));
        let printed = String::from_utf8(output.stdout).unwrap();
        for comment in [
            "# Settings.\n",
            "title = \"x\"  # shown\n",
            "    # Every interface.\n",
        ] {
            assert!(
                printed.contains(comment),
                "{name} keeps {comment:?}:\n{printed}"
            );
        }
    }
    let lists = [
        ("l.toml", "ports = [\n  80,  # plain\n  # TLS\n  443,\n]\n"),
        ("l.yaml", "ports:\n  - 80  # plain\n  # TLS\n  - 443\n"),
    ];
    for (name, text) in lists {
        let input = dir.file(name);
        fs::write(&input, text).unwrap();
        let output = darl(&["convert", input.to_str().unwrap(), "-o", "-"]);
        assert!(output.status.success(), "{name}: {}", stderr(&output));
        let printed = String::from_utf8(output.stdout).unwrap();
        assert!(
            printed.contains("ports = [\n    80  # plain\n    # TLS\n    443\n]\n"),
            "{name} keeps its list comments:\n{printed}"
        );
    }
    let blocks = dir.file("b.kdl");
    let text = "/*\n * The service.\n *\n * Second.\n */\ntitle \"x\" /* shown */\nserver {\n  host \"h\"\n  /* the end\n     of the block */\n}\n";
    fs::write(&blocks, text).unwrap();
    let output = darl(&["convert", blocks.to_str().unwrap(), "-o", "-"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let printed = String::from_utf8(output.stdout).unwrap();
    let expected = "# The service.\n#\n# Second.\ntitle = \"x\"  # shown\n\nserver {\n    host = \"h\"\n    # the end\n    # of the block\n}\n";
    assert!(
        printed.ends_with(expected),
        "KDL block comments become line comments:\n{printed}"
    );
    let slashdash = dir.file("sd.kdl");
    let text = "/-old \"y\"\nserver /* the HTTP side */ {\n  host \"h\" /-\"::\"  // all\n  /-tls {\n    cert \"a.pem\"\n  }\n}\n";
    fs::write(&slashdash, text).unwrap();
    let output = darl(&["convert", slashdash.to_str().unwrap(), "-o", "-"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let printed = String::from_utf8(output.stdout).unwrap();
    let expected = "# /-old \"y\"\nserver {  # the HTTP side\n    host = \"h\"  # /-\"::\"; all\n    # /-tls {\n    #   cert \"a.pem\"\n    # }\n}\n";
    assert!(
        printed.ends_with(expected),
        "KDL slashdash and inline comments are kept:\n{printed}"
    );
    let yaml = dir.file("c.yaml");
    fs::write(&yaml, "base: &b\n  retries: 3\ncopy: *b\n").unwrap();
    let output = darl(&["convert", yaml.to_str().unwrap(), "-o", "-"]);
    let printed = String::from_utf8(output.stdout).unwrap();
    assert!(
        printed.contains("# expanded from a YAML alias\ncopy {"),
        "{printed}"
    );
}

#[test]
fn test_convert_keeps_strings_without_a_schema() {
    let scratch = ScratchDir::new("plain");
    let out = scratch.file("training.darl");
    let output = convert("valid.json", &out, &[]);
    assert!(output.status.success(), "{}", stderr(&output));
    let text = fs::read_to_string(&out).unwrap();
    assert!(text.contains("checkpoint_every = \"30m\"\n"), "{text}");
}

#[test]
fn test_convert_writes_nothing_for_an_invalid_config() {
    let scratch = ScratchDir::new("invalid");
    let out = scratch.file("broken.darl");
    let schema = example(SCHEMA);
    let output = convert("broken.json", &out, &["--schema", schema.to_str().unwrap()]);
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("nothing was written"),
        "{}",
        stderr(&output)
    );
    assert!(!out.exists());
}

#[test]
fn test_convert_refuses_to_overwrite_without_force() {
    let scratch = ScratchDir::new("overwrite");
    let out = scratch.file("training.darl");
    fs::write(&out, "keep = me\n").unwrap();
    let refused = convert("valid.json", &out, &[]);
    assert!(!refused.status.success());
    assert_eq!(fs::read_to_string(&out).unwrap(), "keep = me\n");
    let forced = convert("valid.json", &out, &["--force"]);
    assert!(forced.status.success(), "{}", stderr(&forced));
}

#[test]
fn test_convert_keeps_native_types_only_with_a_schema() {
    let scratch = ScratchDir::new("native");
    let input = scratch.file("release.toml");
    fs::write(&input, "released = 1979-05-27\nname = \"v1\"\n").unwrap();
    let schema = scratch.file("release.schema.darl");
    fs::write(&schema, "released: Date\nname: String\n").unwrap();
    let plain = scratch.file("plain.darl");
    let output = darl(&[
        "convert",
        input.to_str().unwrap(),
        "-o",
        plain.to_str().unwrap(),
    ]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("lose their type"),
        "{}",
        stderr(&output)
    );
    let typed = scratch.file("typed.darl");
    let args = [
        "convert",
        input.to_str().unwrap(),
        "--schema",
        schema.to_str().unwrap(),
        "-o",
        typed.to_str().unwrap(),
    ];
    let output = darl(&args);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(
        !stderr(&output).contains("lose their type"),
        "{}",
        stderr(&output)
    );
    let text = fs::read_to_string(&typed).unwrap();
    assert!(text.contains("released = \"1979-05-27\""), "{text}");
    let checked = darl(&["check-config", typed.to_str().unwrap()]);
    assert!(checked.status.success(), "{}", stderr(&checked));
}

#[test]
fn test_fmt_rewrites_files_in_place_and_check_writes_nothing() {
    let scratch = ScratchDir::new("fmt");
    let messy = scratch.file("messy.darl");
    let text = "# The service.\n\nname =   \"api\"   # shown\nserver{port=8080, tags=[\"a\",\"b\"]}\n# The end.\n";
    fs::write(&messy, text).unwrap();
    let checked = darl(&["fmt", "--check", messy.to_str().unwrap()]);
    assert!(!checked.status.success());
    assert!(
        stderr(&checked).contains("is not formatted"),
        "{}",
        stderr(&checked)
    );
    assert_eq!(
        fs::read_to_string(&messy).unwrap(),
        text,
        "--check writes nothing"
    );
    let output = darl(&["fmt", messy.to_str().unwrap()]);
    assert!(output.status.success(), "{}", stderr(&output));
    let expected = "\
#:darl 0.1

# The service.

name = \"api\"  # shown

server {
    port = 8080
    tags = [\"a\", \"b\"]
}

# The end.
";
    assert_eq!(fs::read_to_string(&messy).unwrap(), expected);
    let again = darl(&["fmt", "--check", messy.to_str().unwrap()]);
    assert!(again.status.success(), "{}", stderr(&again));
}

#[test]
fn test_fmt_formats_schemas_keeping_comments_and_chains() {
    let scratch = ScratchDir::new("fmt-schema");
    let schema = scratch.file("s.schema.darl");
    let text = "# Ports.\ntype Port = Int where 1 <= it <= 65535  # no zero\nserver {\n  port: Port = 8080\n  # end\n}\n...  # anything else\n";
    fs::write(&schema, text).unwrap();
    let output = darl(&["fmt", schema.to_str().unwrap()]);
    assert!(output.status.success(), "{}", stderr(&output));
    let expected = "\
#:darl 0.1

# Ports.
type Port = Int where 1 <= it <= 65535  # no zero

server {
    port: Port = 8080
    # end
}
...  # anything else
";
    assert_eq!(fs::read_to_string(&schema).unwrap(), expected);
    let examples = [
        example(SCHEMA),
        example("valid.darl"),
        PathBuf::from(SERVICE_DIR).join("service.schema.darl"),
        PathBuf::from(SERVICE_DIR).join("prod.darl"),
    ];
    for path in examples {
        let output = darl(&["fmt", "--check", path.to_str().unwrap()]);
        assert!(
            output.status.success(),
            "{} is formatted: {}",
            path.display(),
            stderr(&output)
        );
    }
}

#[test]
fn test_fmt_refuses_other_formats() {
    let output = darl(&["fmt", "--check", example("valid.json").to_str().unwrap()]);
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("is not a Darl file"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn test_check_reads_each_document_of_a_yaml_stream_on_its_own() {
    let scratch = ScratchDir::new("stream");
    let schema = scratch.file("s.schema.darl");
    fs::write(&schema, "name: String\nport: Int = 80\n").unwrap();
    let stream = scratch.file("stream.yaml");
    fs::write(&stream, "name: a\nport: 1\n---\nname: b\n").unwrap();
    let schema = schema.to_str().unwrap();
    let output = darl(&["check-config", stream.to_str().unwrap(), "--schema", schema]);
    assert!(output.status.success(), "{}", stderr(&output));
    fs::write(&stream, "name: a\n---\nname: 2\n").unwrap();
    let output = darl(&["check-config", stream.to_str().unwrap(), "--schema", schema]);
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("stream.yaml:3:7"),
        "{}",
        stderr(&output)
    );
    let layer = scratch.file("layer.yaml");
    fs::write(&layer, "name: c\n").unwrap();
    fs::write(&stream, "name: a\n---\nname: b\n").unwrap();
    let args = [
        "check-config",
        layer.to_str().unwrap(),
        stream.to_str().unwrap(),
        "--schema",
        schema,
    ];
    let output = darl(&args);
    assert!(
        stderr(&output).contains("DRL1315"),
        "a stream is not a layer: {}",
        stderr(&output)
    );
}

#[test]
fn test_check_reads_an_empty_yaml_file_as_an_empty_document() {
    let scratch = ScratchDir::new("empty-yaml");
    let schema = scratch.file("s.schema.darl");
    fs::write(&schema, "name: String\n").unwrap();
    let config = scratch.file("c.yaml");
    for text in ["", "# just a comment\n"] {
        fs::write(&config, text).unwrap();
        let output = darl(&[
            "check-config",
            config.to_str().unwrap(),
            "--schema",
            schema.to_str().unwrap(),
        ]);
        assert!(!output.status.success(), "{text:?} has no `name`");
        assert!(stderr(&output).contains("DRL2003"), "{}", stderr(&output));
    }
}

#[test]
fn test_check_writes_deferred_constraints_as_smt_lib_scripts() {
    let scratch = ScratchDir::new("smt");
    let file = |name: &str| PathBuf::from(SERVICE_DIR).join(name);
    let (base, prod, schema) = (
        file("base.json"),
        file("prod.darl"),
        file("service.schema.darl"),
    );
    let dir = scratch.file("smt");
    let output = darl(&[
        "check-config",
        base.to_str().unwrap(),
        prod.to_str().unwrap(),
        "--schema",
        schema.to_str().unwrap(),
        "--smt",
        dir.to_str().unwrap(),
    ]);
    assert!(output.status.success(), "{}", stderr(&output));
    let names: Vec<String> = fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    let mut names = names;
    names.sort();
    assert_eq!(
        names,
        ["contract-3.smt2", "contract-4.smt2"],
        "the holes' types are not queries"
    );
    let script = fs::read_to_string(dir.join("contract-4.smt2")).unwrap();
    for line in [
        "(declare-const |REPLICAS_MAX| Int)\n",
        "(assert (>= |REPLICAS_MAX| 1))\n",
        "(assert (not (<= 6 |REPLICAS_MAX|)))\n(check-sat)\n",
    ] {
        assert!(script.contains(line), "{script}");
    }
}

#[test]
fn test_check_links_imported_schemas_and_reports_in_their_files() {
    let scratch = ScratchDir::new("imports");
    fs::create_dir_all(scratch.file("lib")).unwrap();
    let write = |name: &str, text: &str| fs::write(scratch.file(name), text).unwrap();
    write(
        "lib/net.schema.darl",
        "type Port = Int where 1 <= it <= 65535\n",
    );
    write(
        "lib/limits.schema.darl",
        "import \"./net.schema.darl\"\ntype Workers = Int where it <= 8\n",
    );
    write(
        "app.schema.darl",
        "import \"./lib/limits.schema.darl\"\nimport \"./lib/net.schema.darl\"\nport: Port\nworkers: Workers\n",
    );
    write("c.darl", "port = 70000\nworkers = 3\n");
    let config = scratch.file("c.darl");
    let schema = scratch.file("app.schema.darl");
    let output = darl(&[
        "check-config",
        config.to_str().unwrap(),
        "--schema",
        schema.to_str().unwrap(),
    ]);
    let text = stderr(&output);
    assert!(!output.status.success());
    assert!(text.contains("lib/net.schema.darl:1:23"), "{text}");
    assert!(
        text.contains("1 problem found"),
        "the file imported twice links once: {text}"
    );
    write(
        "lib/net.schema.darl",
        "import \"../app.schema.darl\"\ntype Port = Int\n",
    );
    let text = stderr(&darl(&[
        "check-config",
        config.to_str().unwrap(),
        "--schema",
        schema.to_str().unwrap(),
    ]));
    assert!(text.contains("DRL2107"), "{text}");
    let check_text = || {
        stderr(&darl(&[
            "check-config",
            config.to_str().unwrap(),
            "--schema",
            schema.to_str().unwrap(),
        ]))
    };
    write("lib/net.schema.darl", "type Port = Int\nport: Int\n");
    let text = check_text();
    assert!(text.contains("DRL2105"), "{text}");
    write(
        "lib/net.schema.darl",
        "type Port = Int\ntype Workers = Int\n",
    );
    let text = check_text();
    assert!(text.contains("DRL2106"), "{text}");
}

#[test]
fn test_check_compat_needs_a_new_major_version_for_breaking_changes() {
    let scratch = ScratchDir::new("compat");
    let old = scratch.file("old.schema.darl");
    let new = scratch.file("new.schema.darl");
    fs::write(&old, "version \"1.2.0\"\nmode: enum { fast, safe }\n").unwrap();
    let compat = |new_text: &str| {
        fs::write(&new, new_text).unwrap();
        darl(&[
            "check-compat",
            new.to_str().unwrap(),
            "--against",
            old.to_str().unwrap(),
        ])
    };
    let output = compat("version \"1.3.0\"\nmode: enum { fast, safe, legacy }\n");
    assert!(output.status.success(), "{}", stderr(&output));
    let output = compat("version \"1.3.0\"\nmode: enum { fast }\n");
    let text = stderr(&output);
    assert!(!output.status.success());
    assert!(
        text.contains("DRL6001") && text.contains("mode = \"safe\""),
        "{text}"
    );
    let output = compat("version \"2.0.0\"\nmode: enum { fast }\n");
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("allowed by the version"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn test_check_schema_reports_problems_without_any_configuration() {
    let scratch = ScratchDir::new("check-schema");
    let schema = scratch.file("s.schema.darl");
    let check = |text: &str| {
        fs::write(&schema, text).unwrap();
        darl(&["check-schema", schema.to_str().unwrap()])
    };
    let output = check("port: Port\ntype Port = Int where 1 <= it <= 65535\n");
    assert!(output.status.success(), "{}", stderr(&output));
    let output = check("port: Prot\ntype Port = Int\n");
    assert!(!output.status.success());
    assert!(stderr(&output).contains("DRL2101"), "{}", stderr(&output));
}

#[test]
fn test_export_writes_a_checked_config_with_defaults_and_exact_numbers() {
    let scratch = ScratchDir::new("export");
    let schema = scratch.file("s.schema.darl");
    fs::write(
        &schema,
        "port: Int = 8080\nbig: Int\nratio: Decimal\ntimeout: Duration\nwhen: Date\n",
    )
    .unwrap();
    let config = scratch.file("c.darl");
    let text = "big = 123456789012345678901234567890\nratio = 0.10\ntimeout = 30s\nwhen = \"2026-01-01\"\n";
    fs::write(&config, text).unwrap();
    let schema_arg = schema.to_str().unwrap();
    let output = darl(&["export", config.to_str().unwrap(), "--schema", schema_arg]);
    assert!(output.status.success(), "{}", stderr(&output));
    let json = String::from_utf8(output.stdout).unwrap();
    for expected in [
        "\"port\": 8080",
        "\"big\": 123456789012345678901234567890",
        "\"ratio\": 0.10",
        "\"timeout\": \"30s\"",
        "\"when\": \"2026-01-01\"",
    ] {
        assert!(json.contains(expected), "{expected} in:\n{json}");
    }
    let out = scratch.file("out.json");
    let to_file = |extra: &[&str]| {
        let mut args = vec!["export", config.to_str().unwrap(), "--schema", schema_arg];
        args.extend_from_slice(&["-o", out.to_str().unwrap()]);
        args.extend_from_slice(extra);
        darl(&args)
    };
    assert!(to_file(&[]).status.success());
    assert!(
        !to_file(&[]).status.success(),
        "an existing file needs --force"
    );
    assert!(to_file(&["--force"]).status.success());
}

#[test]
fn test_infinity_is_a_symbol_the_schema_reads_and_never_a_string() {
    let scratch = ScratchDir::new("infinity");
    let schema = scratch.file("s.schema.darl");
    fs::write(
        &schema,
        "norm: Decimal | Inf where it > 0\nfloor: Decimal | Inf where it < inf\nplain: Decimal\n",
    )
    .unwrap();
    let schema = schema.to_str().unwrap();
    let check = |name: &str, text: &str| {
        let config = scratch.file(name);
        fs::write(&config, text).unwrap();
        darl(&["check-config", config.to_str().unwrap(), "--schema", schema])
    };
    let output = check("ok.darl", "norm = inf\nfloor = -inf\nplain = 1.5\n");
    assert!(output.status.success(), "{}", stderr(&output));
    let text = stderr(&check(
        "bad.darl",
        "norm = \"inf\"\nfloor = -inf\nplain = inf\n",
    ));
    assert!(
        text.contains("`norm`") && text.contains("`plain`"),
        "{text}"
    );

    let toml = scratch.file("c.toml");
    fs::write(&toml, "norm = inf\nfloor = -inf\nplain = 1.5\n").unwrap();
    let converted = darl(&[
        "convert",
        toml.to_str().unwrap(),
        "--schema",
        schema,
        "-o",
        "-",
    ]);
    let text = String::from_utf8_lossy(&converted.stdout).into_owned();
    assert!(text.contains("norm = inf\nfloor = -inf"), "{text}");
    let exported = darl(&["export", toml.to_str().unwrap(), "--schema", schema]);
    assert!(!exported.status.success());
    assert!(
        stderr(&exported).contains("JSON has no infinity"),
        "{}",
        stderr(&exported)
    );
}

#[test]
fn test_annotations_check_by_name_and_come_from_yaml_tags() {
    let scratch = ScratchDir::new("annotations");
    let schema = scratch.file("s.schema.darl");
    fs::write(
        &schema,
        "bucket: String | @Ref String\nzones: @GetAZs String\nname: String\n",
    )
    .unwrap();
    let schema = schema.to_str().unwrap();
    let check = |name: &str, text: &str| {
        let config = scratch.file(name);
        fs::write(&config, text).unwrap();
        darl(&["check-config", config.to_str().unwrap(), "--schema", schema])
    };
    let ok = check(
        "ok.darl",
        "bucket = @Ref \"MyBucket\"\nzones = @GetAZs \"\"\nname = \"x\"\n",
    );
    assert!(ok.status.success(), "{}", stderr(&ok));
    let text = stderr(&check(
        "bad.darl",
        "bucket = @Sub \"x\"\nzones = \"\"\nname = @Ref \"x\"\n",
    ));
    for path in ["`bucket`", "`zones`", "`name`"] {
        assert!(text.contains(path), "{path}: {text}");
    }

    let yaml = scratch.file("c.yaml");
    fs::write(&yaml, "bucket: !Ref MyBucket\nzones: !GetAZs ''\nname: x\n").unwrap();
    let checked = darl(&["check-config", yaml.to_str().unwrap(), "--schema", schema]);
    assert!(checked.status.success(), "{}", stderr(&checked));
    let converted = darl(&["convert", yaml.to_str().unwrap(), "-o", "-"]);
    let text = String::from_utf8_lossy(&converted.stdout).into_owned();
    assert!(text.contains("bucket = @Ref \"MyBucket\""), "{text}");
    let exported = darl(&["export", yaml.to_str().unwrap(), "--schema", schema]);
    assert!(!exported.status.success());
    assert!(
        stderr(&exported).contains("JSON has no annotations"),
        "{}",
        stderr(&exported)
    );
    let path = yaml.to_str().unwrap();
    let exported = darl(&["export", path, "--schema", schema, "--to", "yaml"]);
    let text = String::from_utf8_lossy(&exported.stdout).into_owned();
    assert!(text.contains("bucket: !Ref MyBucket"), "{text}");
}

#[test]
fn test_check_reports_every_rejected_value_and_checks_the_rest() {
    let scratch = ScratchDir::new("read-past");
    let schema = scratch.file("s.schema.darl");
    fs::write(
        &schema,
        "port: Int where it > 0\nratio: Decimal\nname: String\n",
    )
    .unwrap();
    let config = scratch.file("c.json");
    fs::write(
        &config,
        r#"{"port": 80, "port": -1, "ratio": 1e99999999999999999999, "name": 5}"#,
    )
    .unwrap();
    let output = darl(&[
        "check-config",
        config.to_str().unwrap(),
        "--schema",
        schema.to_str().unwrap(),
    ]);
    let text = stderr(&output);
    assert!(!output.status.success());
    for code in ["DRL1109", "DRL1106", "DRL2002"] {
        assert!(text.contains(code), "{code}: {text}");
    }
    // The first `port` is kept, and the rejected `ratio` is not also missing.
    assert!(
        !text.contains("DRL2001") && !text.contains("DRL2003"),
        "{text}"
    );
    assert!(text.contains("3 problems found"), "{text}");
}

/// A prover that logs each request to `requests` and gives `answer`.
fn fake_prover(scratch: &ScratchDir, name: &str, answer: &str) -> PathBuf {
    let path = scratch.file(name);
    let log = scratch.file(&format!("{name}.requests"));
    let script = format!(
        "#!/bin/sh\nwhile IFS= read -r line; do\n  printf '%s\\n' \"$line\" >> '{}'\n  echo '{answer}'\ndone\n",
        log.display()
    );
    fs::write(&path, script).unwrap();
    let mut permissions = fs::metadata(&path).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
    fs::set_permissions(&path, permissions).unwrap();
    path
}

/// A prover that reads requests and never answers.
fn silent_prover(scratch: &ScratchDir) -> PathBuf {
    let path = scratch.file("silent");
    fs::write(&path, "#!/bin/sh\nexec sleep 60\n").unwrap();
    let mut permissions = fs::metadata(&path).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
    fs::set_permissions(&path, permissions).unwrap();
    path
}

#[test]
fn test_check_settles_range_constraints_without_a_prover() {
    let dir = ScratchDir::new("ranges");
    let schema = dir.file("s.darl");
    fs::write(
        &schema,
        "max: Int = ${MAX} where it >= 2\nreplicas: Int where 1 <= it <= max\n",
    )
    .unwrap();
    let config = dir.file("c.darl");
    fs::write(&config, "replicas = 1\n").unwrap();
    let text = stderr(&darl(&[
        "check-config",
        config.to_str().unwrap(),
        "--schema",
        schema.to_str().unwrap(),
    ]));
    // `1 <= MAX` holds for every MAX the type allows; `MAX >= 2` does not.
    assert!(text.contains("1 constraint proved, 2 deferred"), "{text}");
    assert!(text.contains("= note: fails when MAX = 1"), "{text}");
}

#[test]
fn test_check_settles_deferred_constraints_with_an_external_prover() {
    let dir = ScratchDir::new("prover");
    let schema = dir.file("s.darl");
    fs::write(
        &schema,
        "gpus: Int = ${GPUS} where it >= 1\nworld_size: Int where it % gpus == 0\n",
    )
    .unwrap();
    let config = dir.file("c.darl");
    fs::write(&config, "world_size = 8\n").unwrap();
    let run = |prover: &Path, extra: &[&str]| {
        let mut args = vec![
            "check-config",
            config.to_str().unwrap(),
            "--schema",
            schema.to_str().unwrap(),
            "--prover",
            prover.to_str().unwrap(),
        ];
        args.extend(extra);
        stderr(&darl(&args))
    };
    let holds = fake_prover(&dir, "holds", r#"{"verdict":"holds"}"#);
    let text = run(&holds, &[]);
    // Ranges decide `GPUS >= 1` without asking; only `8 % GPUS == 0` is asked.
    assert!(text.contains("= note: fails when GPUS = 0"), "{text}");
    assert!(text.contains("1 constraint proved, 2 deferred"), "{text}");
    let requests = fs::read_to_string(dir.file("holds.requests")).unwrap();
    assert_eq!(requests.lines().count(), 1, "{requests}");
    let first: Value = serde_json::from_str(requests.lines().next().unwrap()).unwrap();
    assert_eq!(first["protocol"], 1);
    assert_eq!(first["residual"]["condition"], "8 % v1 == 0");
    assert_eq!(first["residual"]["variables"][0]["hole"], "GPUS");
    assert_eq!(
        first["residual"]["variables"][0]["constraints"][0],
        "v1 >= 1"
    );
    let fails = fake_prover(
        &dir,
        "fails",
        r#"{"verdict":"fails","binding":{"GPUS":"3"}}"#,
    );
    let text = run(&fails, &[]);
    assert!(text.contains("fails: fails when GPUS = 3"), "{text}");
    let garbled = fake_prover(&dir, "garbled", "maybe");
    let text = run(&garbled, &[]);
    assert!(
        text.contains("no answer: the prover said `maybe`"),
        "{text}"
    );
    let missing = darl(&[
        "check-config",
        config.to_str().unwrap(),
        "--schema",
        schema.to_str().unwrap(),
        "--prover",
        "no-such-prover",
    ]);
    let text = stderr(&missing);
    assert!(missing.status.success(), "{text}");
    assert!(
        text.contains("checking without a prover") && text.contains("3 deferred"),
        "{text}"
    );
    let text = run(&silent_prover(&dir), &["--prover-timeout", "1"]);
    assert!(text.contains("no answer: timed out after 1s"), "{text}");
}

#[test]
fn test_check_compat_writes_undecided_changes_with_their_residuals() {
    let scratch = ScratchDir::new("compat-undecided");
    let old = scratch.file("old.schema.darl");
    let new = scratch.file("new.schema.darl");
    let undecided = scratch.file("undecided.json");
    fs::write(&old, "limits: {x: Int where it % 2 == 0}\n").unwrap();
    fs::write(&new, "limits: {x: Int where it % 4 == 0}\n").unwrap();
    let text = stderr(&darl(&[
        "check-compat",
        new.to_str().unwrap(),
        "--against",
        old.to_str().unwrap(),
        "--undecided",
        undecided.to_str().unwrap(),
    ]));
    assert!(text.contains("DRL6002"), "{text}");
    let written: Value = serde_json::from_str(&fs::read_to_string(&undecided).unwrap()).unwrap();
    assert_eq!(
        written,
        serde_json::json!([{
            "path": "limits.x",
            "old": ["it % 2 == 0"],
            "new": "it % 4 == 0",
            "asked": false,
            "residual": {
                "condition": "v1 % 4 == 0",
                "variables": [{
                    "name": "v1",
                    "hole": "it",
                    "kind": "Int",
                    "constraints": ["v1 % 2 == 0"],
                }],
            },
        }])
    );
}

#[test]
fn test_check_compat_decides_refinement_changes_with_a_prover() {
    let scratch = ScratchDir::new("compat-prover");
    let old = scratch.file("old.schema.darl");
    let new = scratch.file("new.schema.darl");
    fs::write(&old, "x: Int where it % 2 == 0\n").unwrap();
    fs::write(&new, "x: Int where it % 4 == 0\n").unwrap();
    let compat = |prover: Option<&Path>| {
        let mut args = vec![
            "check-compat".to_owned(),
            new.to_str().unwrap().to_owned(),
            "--against".to_owned(),
            old.to_str().unwrap().to_owned(),
        ];
        if let Some(prover) = prover {
            args.extend(["--prover".to_owned(), prover.to_str().unwrap().to_owned()]);
        }
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        stderr(&darl(&args))
    };
    // Without a prover, a change that is no range is not proven.
    assert!(compat(None).contains("DRL6002"), "{}", compat(None));
    // A prover that proves it accepts every old value leaves nothing to report.
    let proving = fake_prover(&scratch, "holds", r#"{"verdict":"holds"}"#);
    let text = compat(Some(&proving));
    assert!(text.contains("accepts every configuration"), "{text}");
    // One that finds a counterexample gives a breaking example, checked
    // against both schemas.
    let refuting = fake_prover(
        &scratch,
        "fails",
        r#"{"verdict":"fails","binding":{"it":"2"}}"#,
    );
    let text = compat(Some(&refuting));
    assert!(text.contains("DRL6001") && text.contains("x = 2"), "{text}");
    // A prover that cannot start is a warning, and the check goes on.
    let text = compat(Some(Path::new("no-such-prover")));
    assert!(
        text.contains("checking without a prover") && text.contains("DRL6002"),
        "{text}"
    );
}

#[test]
fn test_check_names_warnings_under_a_top_level_list_by_index() {
    let dir = ScratchDir::new("list-lint");
    let config = dir.file("c.json");
    fs::write(&config, "[{\"db_password\": \"hunter2\"}]\n").unwrap();
    let schema = dir.file("s.schema.darl");
    fs::write(&schema, "").unwrap();
    let output = darl(&[
        "check-config",
        config.to_str().unwrap(),
        "--schema",
        schema.to_str().unwrap(),
        "--type",
        "[{db_password: String}]",
    ]);
    let text = stderr(&output);
    assert!(text.contains("`[0].db_password` holds a secret"), "{text}");
}

#[test]
fn test_check_warns_about_pitfalls_any_configuration_may_have() {
    let dir = ScratchDir::new("lint");
    let base = dir.file("base.yaml");
    let base_text = "country: no\ndb:\n  password: hunter2\n  password_file: /run/pw\nid: 9007199254740993\nport: 8080\nratio: 0.1000000000000000055\nreplicas: 2\n";
    fs::write(&base, base_text).unwrap();
    let prod = dir.file("prod.yaml");
    fs::write(&prod, "port: \"8080\"\nreplicas: 2\n").unwrap();
    let schema = dir.file("s.schema.darl");
    let schema_text = "country: String\ndb {\n    password: String\n    password_file: String\n}\nid: Int\nport: Int | String\nratio: Decimal\nreplicas: Int\n";
    fs::write(&schema, schema_text).unwrap();
    let run = |extra: &[&str]| {
        let mut args = vec![
            "check-config",
            base.to_str().unwrap(),
            prod.to_str().unwrap(),
            "--schema",
            schema.to_str().unwrap(),
        ];
        args.extend_from_slice(extra);
        darl(&args)
    };
    let output = run(&[]);
    let text = stderr(&output);
    assert!(output.status.success(), "warnings only: {text}");
    let codes: Vec<&str> = text
        .lines()
        .filter_map(|line| line.strip_prefix("warning["))
        .map(|line| &line[..7])
        .collect();
    assert_eq!(
        codes,
        [
            "DRL3001", "DRL3003", "DRL3002", "DRL3006", "DRL3004", "DRL3005"
        ],
        "{text}"
    );
    assert!(text.contains("`${DB_PASSWORD}`"), "{text}");
    assert!(!text.contains("password_file"), "{text}");
    let text = stderr(&run(&["--allow", "plain-secret", "--allow", "DRL3001"]));
    assert!(
        !text.contains("DRL3003") && !text.contains("DRL3001"),
        "{text}"
    );
    assert!(text.contains("DRL3002"), "{text}");
}

#[test]
fn test_explain_prints_a_code_found_by_code_or_name() {
    for asked in ["DRL2004", "unknown-key"] {
        let output = darl(&["explain", asked]);
        assert!(output.status.success(), "{}", stderr(&output));
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.starts_with("## DRL2004 unknown-key\n"), "{text}");
        assert!(text.contains("A key the record does not list"), "{text}");
    }
    let unknown = darl(&["explain", "no-such-code"]);
    assert!(!unknown.status.success());
    assert!(stderr(&unknown).contains("`no-such-code` is not a diagnostic code"));
}

#[test]
fn test_check_names_each_code_in_every_format_and_rejects_an_unknown_allow() {
    let dir = ScratchDir::new("code-names");
    let schema = dir.file("s.schema.darl");
    fs::write(&schema, "port: Int\n").unwrap();
    let config = dir.file("c.json");
    fs::write(&config, r#"{ "port": 1, "extra": 2 }"#).unwrap();
    let check = |extra: &[&str]| {
        let mut args = vec!["check-config", config.to_str().unwrap()];
        args.extend_from_slice(&["--schema", schema.to_str().unwrap()]);
        args.extend_from_slice(extra);
        darl(&args)
    };
    assert!(stderr(&check(&[])).contains("error[DRL2004 unknown-key]:"));
    let json = String::from_utf8(check(&["--format", "json"]).stdout).unwrap();
    assert!(json.contains(r#""name":"unknown-key""#), "{json}");
    let sarif = check(&["--format", "sarif"]);
    assert!(!sarif.status.success());
    let log: Value = serde_json::from_slice(&sarif.stdout).expect("one SARIF log");
    assert_eq!(log["version"], "2.1.0");
    let run = &log["runs"][0];
    let rule = &run["tool"]["driver"]["rules"][0];
    assert_eq!(rule["id"], "DRL2004");
    assert_eq!(rule["name"], "unknown-key");
    let help = rule["helpUri"].as_str().unwrap();
    assert!(
        help.ends_with("docs/codes.md#drl2004-unknown-key"),
        "{help}"
    );
    let result = &run["results"][0];
    assert_eq!(result["ruleId"], "DRL2004");
    assert_eq!(result["level"], "error");
    let location = &result["locations"][0]["physicalLocation"];
    assert!(
        location["artifactLocation"]["uri"]
            .as_str()
            .unwrap()
            .ends_with("c.json")
    );
    assert_eq!(location["region"]["startLine"], 1);
    assert_eq!(location["region"]["startColumn"], 14);
    let typo = check(&["--allow", "plain-secrets"]);
    assert!(!typo.status.success());
    assert!(stderr(&typo).contains("`plain-secrets` is not a diagnostic code"));
}

#[test]
fn test_check_allow_leaves_out_schema_warnings_too() {
    let dir = ScratchDir::new("allow-schema");
    let schema = dir.file("s.schema.darl");
    fs::write(
        &schema,
        "max-min: Int\nmax: Int\nmin: Int\nx: Int where it <= max-min\n",
    )
    .unwrap();
    let config = dir.file("c.darl");
    fs::write(&config, "max-min = 5\nmax = 9\nmin = 1\nx = 3\n").unwrap();
    let run = |extra: &[&str]| {
        let mut args = vec![
            "check-config",
            config.to_str().unwrap(),
            "--schema",
            schema.to_str().unwrap(),
        ];
        args.extend_from_slice(extra);
        stderr(&darl(&args))
    };
    assert!(run(&[]).contains("DRL2111"), "the schema warns");
    let text = run(&["--allow", "DRL2111"]);
    assert!(!text.contains("DRL2111"), "{text}");
}

#[test]
fn test_export_writes_toml_yaml_and_kdl_that_read_back_the_same() {
    let scratch = ScratchDir::new("export-formats");
    let schema = scratch.file("s.schema.darl");
    let schema_text =
        "port: Int = 8080\nwhen: Date\nroutes: [{ path: String }]\nnote: (String | Null)?\n";
    fs::write(&schema, schema_text).unwrap();
    let config = scratch.file("c.darl");
    let text = "when = \"2026-01-01\"\nroutes = [{ path = \"/a\" }, { path = \"/b\" }]\n";
    fs::write(&config, text).unwrap();
    let export = |config: &Path, to: &str| {
        let schema = schema.to_str().unwrap();
        darl(&[
            "export",
            config.to_str().unwrap(),
            "--schema",
            schema,
            "--to",
            to,
        ])
    };
    let toml = export(&config, "toml");
    let toml_text = String::from_utf8(toml.stdout).unwrap();
    for expected in ["port = 8080", "when = 2026-01-01", "[[routes]]"] {
        assert!(toml_text.contains(expected), "{expected} in:\n{toml_text}");
    }
    let named = scratch.file("named.toml");
    let to_named = darl(&[
        "export",
        config.to_str().unwrap(),
        "--schema",
        schema.to_str().unwrap(),
        "-o",
        named.to_str().unwrap(),
    ]);
    assert!(to_named.status.success(), "{}", stderr(&to_named));
    assert_eq!(fs::read_to_string(&named).unwrap(), toml_text);
    let yaml = export(&config, "yaml");
    let yaml_text = String::from_utf8(yaml.stdout).unwrap();
    assert!(yaml_text.contains("port: 8080"), "{yaml_text}");
    let kdl = export(&config, "kdl");
    let kdl_text = String::from_utf8(kdl.stdout).unwrap();
    assert!(
        kdl_text.contains("routes {\n    path \"/a\"\n}"),
        "{kdl_text}"
    );
    let written = [
        ("back.toml", toml_text),
        ("back.yaml", yaml_text),
        ("back.kdl", kdl_text),
    ];
    for (name, written) in written {
        let back = scratch.file(name);
        fs::write(&back, written).unwrap();
        let output = export(&back, "json");
        assert!(output.status.success(), "{name}: {}", stderr(&output));
    }

    let with_null = scratch.file("null.darl");
    fs::write(&with_null, format!("{text}note = null\n")).unwrap();
    let refused = export(&with_null, "toml");
    assert!(!refused.status.success());
    assert!(
        stderr(&refused).contains("`note`: TOML has no null"),
        "{}",
        stderr(&refused)
    );
    assert!(export(&with_null, "yaml").status.success());
}

#[test]
fn test_export_writes_nothing_for_errors_or_unbound_values() {
    let scratch = ScratchDir::new("export-refused");
    let out = scratch.file("out.json");
    let broken = example("broken.json");
    let schema = example(SCHEMA);
    let output = darl(&[
        "export",
        broken.to_str().unwrap(),
        "--schema",
        schema.to_str().unwrap(),
        "-o",
        out.to_str().unwrap(),
    ]);
    assert!(!output.status.success());
    assert!(!out.exists());
    let file = |name: &str| PathBuf::from(SERVICE_DIR).join(name);
    let output = darl(&[
        "export",
        file("base.json").to_str().unwrap(),
        file("prod.darl").to_str().unwrap(),
        "--schema",
        file("service.schema.darl").to_str().unwrap(),
        "-o",
        out.to_str().unwrap(),
    ]);
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("wait for `PUBLIC_HOST`, `REPLICAS_MAX`"),
        "{}",
        stderr(&output)
    );
    assert!(!out.exists());
}

#[test]
fn test_symbols_round_trip_through_convert_set_infer_and_export() {
    let scratch = ScratchDir::new("symbols");
    let schema = scratch.file("s.schema.darl");
    fs::write(&schema, "mode: enum { fast, safe }\nname: String\n").unwrap();
    let json = scratch.file("c.json");
    fs::write(&json, r#"{ "mode": "fast", "name": "api" }"#).unwrap();
    let schema_arg = schema.to_str().unwrap();
    let output = darl(&[
        "convert",
        json.to_str().unwrap(),
        "--schema",
        schema_arg,
        "-o",
        "-",
    ]);
    assert!(output.status.success(), "{}", stderr(&output));
    let printed = String::from_utf8(output.stdout).unwrap();
    assert!(
        printed.contains("mode = fast\nname = \"api\"\n"),
        "enum fields become symbols, strings stay quoted:\n{printed}"
    );
    let config = scratch.file("c.darl");
    fs::write(&config, "mode = fast\nname = \"api\"\n").unwrap();
    let set = |extra: &[&str]| {
        let mut args = vec![
            "check-config",
            config.to_str().unwrap(),
            "--schema",
            schema_arg,
        ];
        args.extend_from_slice(extra);
        darl(&args)
    };
    assert!(
        set(&["--set", "mode=safe", "--set", "name=llama"])
            .status
            .success()
    );
    let inferred = darl(&["infer-schema", config.to_str().unwrap()]);
    let inferred = String::from_utf8(inferred.stdout).unwrap();
    assert!(inferred.contains("mode: enum { fast }"), "{inferred}");
    let output = darl(&["export", config.to_str().unwrap(), "--schema", schema_arg]);
    let exported = String::from_utf8(output.stdout).unwrap();
    assert!(exported.contains("\"mode\": \"fast\""), "{exported}");
}

#[test]
fn test_json_schema_writes_what_json_schema_can_say() {
    let schema = example(SCHEMA);
    let output = darl(&["json-schema", schema.to_str().unwrap()]);
    assert!(output.status.success(), "{}", stderr(&output));
    let written: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        written["$schema"],
        "https://json-schema.org/draft/2020-12/schema"
    );
    assert_eq!(written["additionalProperties"], false);
    let required = written["required"].as_array().unwrap();
    assert!(!required.contains(&Value::from("precision")), "defaulted");
    assert!(required.contains(&Value::from("data_path")));
    assert_eq!(
        written["$defs"]["GpuCount"],
        serde_json::json!({ "type": "integer", "minimum": 1, "maximum": 4096 })
    );
    let model = &written["properties"]["model"]["properties"];
    assert_eq!(model["hidden_size"]["exclusiveMinimum"], 0);
    assert_eq!(
        model["num_heads"]["$comment"], "darl: where hidden_size % it == 0",
        "a clause naming another field stays a comment"
    );
    let precision = &written["properties"]["precision"];
    assert_eq!(precision["$ref"], "#/$defs/Precision");
    assert_eq!(precision["default"], "bf16");
}

#[test]
fn test_json_schema_maps_every_type_form() {
    let scratch = ScratchDir::new("json-schema");
    let schema = scratch.file("forms.schema.darl");
    fs::write(
        &schema,
        "name: String where len(it) >= 1 && it =~ \"^[a-z]\"\n\
         tags: [Ident] where len(it) <= 3\n\
         labels: {[String]: Int}\n\
         memory: K8sMemory = 512Mi\n\
         limit: Decimal | Inf\n\
         nickname: String?\n\
         replicas: Int = ${REPLICAS} where 1 <= it <= nodes\n\
         nodes: Int\n\
         extra {\n    ...: Int\n}\n",
    )
    .unwrap();
    let output = darl(&["json-schema", schema.to_str().unwrap()]);
    assert!(output.status.success(), "{}", stderr(&output));
    let written: Value = serde_json::from_slice(&output.stdout).unwrap();
    let properties = &written["properties"];
    assert_eq!(properties["name"]["minLength"], 1);
    assert_eq!(properties["name"]["pattern"], "^[a-z]");
    assert_eq!(properties["tags"]["maxItems"], 3);
    assert_eq!(
        properties["labels"]["additionalProperties"]["type"],
        "integer"
    );
    assert_eq!(properties["memory"]["default"], "512Mi");
    assert_eq!(
        properties["limit"]["anyOf"][1], false,
        "no JSON value is infinity"
    );
    assert_eq!(
        properties["extra"]["additionalProperties"]["type"],
        "integer"
    );
    let replicas = &properties["replicas"];
    assert!(replicas.get("default").is_none(), "a hole is no default");
    assert_eq!(replicas["minimum"], 1);
    assert_eq!(replicas["$comment"], "darl: where 1 <= it <= nodes");
    let required = written["required"].as_array().unwrap();
    for absent in ["nickname", "replicas", "memory"] {
        assert!(!required.contains(&Value::from(absent)), "{absent}");
    }
    let memory_units = written["$defs"]["K8sMemory"]["anyOf"][1]["pattern"]
        .as_str()
        .unwrap();
    assert!(memory_units.contains("|Gi|"), "{memory_units}");
}
