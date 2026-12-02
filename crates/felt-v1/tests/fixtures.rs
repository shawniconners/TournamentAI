use serde_json::Value;
use std::{fs, path::PathBuf};
use tournamentai_felt_v1::{
    apply_op, execute_felt_shot, felt_num, final_shot, Instruction, Op, Racket, Shape,
};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn fixture(name: &str) -> Value {
    serde_json::from_slice(&fs::read(root().join("tests/reference-fixtures").join(name)).unwrap())
        .unwrap()
}
fn array(value: &Value) -> Vec<f64> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_f64().unwrap())
        .collect()
}
fn shape(value: &Value) -> Shape {
    Shape {
        code_lines: value["codeLines"].as_u64().unwrap() as usize,
        constants: value["constants"].as_u64().unwrap() as usize,
        variables: value["variables"].as_u64().unwrap() as usize,
    }
}
fn racket(value: &Value) -> Racket {
    Racket {
        constants: array(&value["constants"]),
        variables: array(&value["variables"]),
        instructions: value["instructions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| Instruction {
                op: row["op"].as_u64().unwrap() as u8,
                dst: row["dst"].as_u64().unwrap() as usize,
                a: row["a"].as_u64().unwrap() as usize,
                b: row["b"].as_u64().unwrap() as usize,
            })
            .collect(),
    }
}
fn exact(actual: f64, expected: &Value, context: &str) {
    let bits = u32::from_str_radix(expected.as_str().unwrap(), 16).unwrap();
    let widened = f64::from(f32::from_bits(bits));
    assert_eq!(
        actual.to_bits(),
        widened.to_bits(),
        "{context}: expected f32={bits:08x}; actual f64={:016x}",
        actual.to_bits()
    );
}
fn exact_variables(actual: &[f64], expected: &Value, context: &str) {
    assert_eq!(actual.len(), expected.as_array().unwrap().len());
    for (index, (value, bits)) in actual.iter().zip(expected.as_array().unwrap()).enumerate() {
        exact(*value, bits, &format!("{context}, Variable {index}"));
    }
}

#[test]
fn frozen_numeric_normalization_and_all_eight_ops() {
    let vectors = fixture("numeric-v1.json");
    for (index, row) in vectors["felt"].as_array().unwrap().iter().enumerate() {
        let input = f64::from_bits(
            u64::from_str_radix(row["input"]["bits64"].as_str().unwrap(), 16).unwrap(),
        );
        exact(
            felt_num(input),
            &row["outputBits32"],
            &format!("normalization vector {index}"),
        );
    }
    for (index, row) in vectors["operations"].as_array().unwrap().iter().enumerate() {
        let op = Op::try_from(row["op"].as_u64().unwrap() as u8).unwrap();
        exact(
            apply_op(op, row["a"].as_f64().unwrap(), row["b"].as_f64().unwrap()),
            &row["outputBits32"],
            &format!("operator vector {index}"),
        );
    }
    println!(
        "Frozen numeric parity: {} normalizations, {} operator vectors.",
        vectors["felt"].as_array().unwrap().len(),
        vectors["operations"].as_array().unwrap().len()
    );
}

#[test]
fn frozen_ordered_instruction_shot_and_double_accumulator() {
    let vectors = fixture("felt-shot-v1.json");
    let row = &vectors["orderedInstructionShot"];
    let racket = racket(&row["racket"]);
    let before = racket.clone();
    let result = execute_felt_shot(
        &racket,
        shape(&row["shape"]),
        &array(&row["visible"]),
        row["previousShot"].as_f64().unwrap(),
        &racket.variables,
    )
    .unwrap();
    exact(result.shot, &row["shotBits32"], "ordered instruction Shot");
    exact_variables(
        &result.variables,
        &row["variablesBits32"],
        "ordered instruction Shot",
    );
    assert_eq!(racket, before);
    for (index, row) in vectors["orderedDoubleAccumulatorAverages"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        let variables = array(&row["variables"]);
        exact(
            final_shot(&variables, variables.len()).unwrap(),
            &row["shotBits32"],
            &format!("f64 average vector {index}"),
        );
    }
}

#[test]
fn every_recorded_micro_shot_matches_exact_variable_and_shot_bits() {
    let mut shots = 0;
    let mut variables = 0;
    for file in [
        "micro-v2-1-cycle.json",
        "micro-v2-3-cycles.json",
        "micro-v2-diverse-3-cycles.json",
    ] {
        let data = fixture(file);
        let shape = shape(&data["input"]["config"]["shape"]);
        let mut matches = Vec::new();
        for cycle in data["cycles"].as_array().unwrap() {
            matches.push(&cycle["practice"]);
            matches.push(&cycle["qualifier"]);
        }
        matches.push(&data["championship"]);
        for record in matches {
            let stage = record["stage"].as_str().unwrap();
            for point in record["sampledPoints"].as_array().unwrap() {
                let ball_index = point["ballIndex"].as_u64().unwrap() as usize;
                let ball = array(&data["input"][stage]["balls"][ball_index]["values"]);
                for shot in point["shots"].as_array().unwrap() {
                    let side = shot["side"].as_u64().unwrap() as usize;
                    let racket = racket(&record["entry"][side]["player"]["racket"]);
                    let before = racket.clone();
                    let state = array(&shot["variablesBefore"]);
                    let result = execute_felt_shot(
                        &racket,
                        shape,
                        &ball[..99],
                        shot["previousShot"].as_f64().unwrap(),
                        &state,
                    )
                    .unwrap();
                    let context = format!(
                        "{file}: {}, point {}, shot {}",
                        record["id"], point["pointIndex"], shots
                    );
                    exact(result.shot, &shot["shotBits32"], &context);
                    exact_variables(&result.variables, &shot["variablesAfterBits32"], &context);
                    assert_eq!(
                        racket, before,
                        "Shot execution must not commit heritable state"
                    );
                    shots += 1;
                    variables += result.variables.len();
                }
            }
        }
    }
    assert!(shots > 0);
    println!("Frozen Micro parity: {shots} shot outputs and {variables} Variable outputs match exact f32 bits, widened to f64.");
}

#[test]
fn persistent_point_vectors_require_explicit_caller_commit_and_failure_never_writes() {
    let vectors = fixture("numeric-v1.json");
    let points = &vectors["persistentPoints"];
    let shape = shape(&points["shape"]);
    let ball = array(&points["ball"]);
    for point in points["points"].as_array().unwrap() {
        let a = racket(&point["before"][0]);
        let b = racket(&point["before"][1]);
        let first = execute_felt_shot(&a, shape, &ball[..99], 0.0, &a.variables).unwrap();
        let second = execute_felt_shot(&b, shape, &ball[..99], first.shot, &b.variables).unwrap();
        assert_eq!(first.variables, array(&point["after"][0]["variables"]));
        assert_eq!(second.variables, array(&point["after"][1]["variables"]));
        assert_eq!(a.variables, array(&point["before"][0]["variables"]));
        assert_eq!(b.variables, array(&point["before"][1]["variables"]));
    }
    let failure = &vectors["failedPoint"];
    let invalid = racket(&failure["before"][0]);
    let before = invalid.clone();
    assert!(execute_felt_shot(&invalid, shape, &ball[..99], 0.0, &invalid.variables).is_err());
    assert_eq!(invalid, before);
}
