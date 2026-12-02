//! Deterministic TEST corpora, not an implementation of the scientific RNG.
//! Expected results come from the unchanged TypeScript Felt source at test time.
use serde_json::{json, Value};
use std::{
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};
use tournamentai_felt_v1::{
    apply_op, execute_felt, execute_felt_shot, felt_num, final_shot, Instruction, Op, Racket, Shape,
};

fn bits(value: f64) -> String {
    format!("{:016x}", value.to_bits())
}
fn encoded(values: &[f64]) -> Vec<String> {
    values.iter().copied().map(bits).collect()
}
fn number(value: f64) -> Value {
    json!({"ok":true,"bits64":bits(value)})
}
fn append_shot(
    output: (&mut Vec<Value>, &mut Vec<Value>),
    racket: &Racket,
    shape: Shape,
    ball: &[f64],
    previous: f64,
    current: &[f64],
    fresh: bool,
) {
    let (requests, expected) = output;
    requests.push(json!({"kind":"shot","fresh":fresh,
        "shape":{"codeLines":shape.code_lines,"constants":shape.constants,"variables":shape.variables},
        "racket":{"instructions":racket.instructions.iter().map(|i|json!({"op":i.op,"dst":i.dst,"a":i.a,"b":i.b})).collect::<Vec<_>>(),"constants":encoded(&racket.constants),"variables":encoded(&racket.variables)},
        "visible":encoded(ball),"previous":bits(previous),"current":encoded(current)}));
    let result = if fresh {
        execute_felt(racket, shape, ball, previous)
    } else {
        execute_felt_shot(racket, shape, ball, previous, current)
    };
    expected.push(match result {
        Ok(result) => {
            json!({"ok":true,"bits64":bits(result.shot),"variables":encoded(&result.variables)})
        }
        Err(_) => json!({"ok":false}),
    });
}

#[test]
fn exact_live_javascript_differential_corpus() {
    let mut requests = Vec::new();
    let mut expected = Vec::new();
    let edges = [
        0.0,
        -0.0,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::MAX,
        -f64::MAX,
        1e39,
        -1e39,
        1e-40,
        -1e-40,
        f32::MAX as f64,
        -(f32::MAX as f64),
        f32::MIN_POSITIVE as f64,
        -(f32::MIN_POSITIVE as f64),
        0.1,
        -0.1,
        1.0,
        -1.0,
        3.0,
        2.0,
        1.0 / 3.0,
    ];
    let mut normalize = edges.to_vec();
    for sign in [0, 0x80000000u32] {
        for exponent in [0, 1, 2, 126, 127, 128, 253, 254, 255] {
            for fraction in [0, 1, 0x3fffff, 0x7ffffe, 0x7fffff] {
                let value = f64::from(f32::from_bits(sign | (exponent << 23) | fraction));
                for offset in [u64::MAX, 0, 1] {
                    normalize.push(f64::from_bits(value.to_bits().wrapping_add(offset)));
                }
            }
        }
    }
    for index in 0..8192u64 {
        normalize.push(f64::from_bits(index.wrapping_mul(0x9e3779b97f4a7c15)));
    }
    for index in 0..512u32 {
        let lower = index.wrapping_mul(2654435761) & 0x7f7fffff;
        let midpoint =
            (f64::from(f32::from_bits(lower)) + f64::from(f32::from_bits(lower + 1))) / 2.0;
        for sign in [1.0, -1.0] {
            let value = midpoint * sign;
            for offset in [u64::MAX, 0, 1] {
                normalize.push(f64::from_bits(value.to_bits().wrapping_add(offset)));
            }
        }
    }
    // Explicit ties at zero/subnormal/normal and exponent transitions, with both
    // even and odd lower significands. Include adjacent f64 values on each side.
    for lower in [
        0, 1, 2, 0x007ffffe, 0x007fffff, 0x00800000, 0x3f7fffff, 0x3f800000, 0x3f800001, 0x7f7ffffe,
    ] {
        let midpoint =
            (f64::from(f32::from_bits(lower)) + f64::from(f32::from_bits(lower + 1))) / 2.0;
        for sign in [1.0, -1.0] {
            let value = midpoint * sign;
            for offset in [u64::MAX, 0, 1] {
                normalize.push(f64::from_bits(value.to_bits().wrapping_add(offset)));
            }
        }
    }
    let normalization_count = normalize.len();
    for value in normalize {
        requests.push(json!({"kind":"normalize","x":bits(value)}));
        expected.push(number(felt_num(value)));
    }

    let mut operation_count = 0;
    for op in 0..8u8 {
        for x in edges {
            for y in edges {
                requests.push(json!({"kind":"op","op":op,"x":bits(x),"y":bits(y)}));
                expected.push(number(apply_op(Op::try_from(op).unwrap(), x, y)));
                operation_count += 1;
            }
        }
        for index in 0..512u32 {
            let x = f64::from(f32::from_bits(index.wrapping_mul(2654435761)));
            let y = f64::from(f32::from_bits(
                index.wrapping_mul(2246822519).wrapping_add(1),
            ));
            requests.push(json!({"kind":"op","op":op,"x":bits(x),"y":bits(y)}));
            expected.push(number(apply_op(Op::try_from(op).unwrap(), x, y)));
            operation_count += 1;
        }
    }
    let mut average_count = 0;
    for variables in [
        vec![],
        vec![0.0],
        vec![f64::NAN],
        vec![f64::INFINITY],
        vec![f64::MAX, f64::MAX],
        vec![f32::MAX as f64, f32::MAX as f64],
        vec![f32::MAX as f64, 1.0, -(f32::MAX as f64)],
        vec![1e20, -1e20, 3.0],
        vec![0.1, 0.2],
        vec![-0.0, -0.0],
    ] {
        for expected_count in [0, variables.len(), variables.len() + 1] {
            requests.push(json!({"kind":"final","variables":encoded(&variables),"expectedCount":expected_count}));
            expected.push(match final_shot(&variables, expected_count) {
                Ok(value) => number(value),
                Err(_) => json!({"ok":false}),
            });
            average_count += 1;
        }
    }

    let before_shots = requests.len();
    for op in 0..8u8 {
        for index in 0..16usize {
            let shape = Shape {
                code_lines: 4,
                constants: 1,
                variables: 2,
            };
            let racket = Racket {
                constants: vec![if index % 2 == 0 { 0.1 } else { 0.0 }],
                variables: vec![6.0, 7.0],
                instructions: vec![
                    Instruction {
                        op,
                        dst: 0,
                        a: 98,
                        b: 99,
                    },
                    Instruction {
                        op: 0,
                        dst: 1,
                        a: 100,
                        b: 102,
                    },
                    Instruction {
                        op: 2,
                        dst: 0,
                        a: 101,
                        b: 0,
                    },
                    Instruction {
                        op: 3,
                        dst: 1,
                        a: 100,
                        b: 99,
                    },
                ],
            };
            let mut ball = vec![0.25; 99];
            ball[98] = edges[index];
            let current = [edges[edges.len() - index - 1], -0.0];
            for fresh in [false, true] {
                append_shot(
                    (&mut requests, &mut expected),
                    &racket,
                    shape,
                    &ball,
                    edges[index],
                    &current,
                    fresh,
                );
            }
        }
    }
    let shape = Shape {
        code_lines: 1,
        constants: 2,
        variables: 2,
    };
    let ball: Vec<_> = (0..99).map(|value| value as f64).collect();
    for address in 0..104 {
        let racket = Racket {
            instructions: vec![Instruction {
                op: 0,
                dst: 0,
                a: address,
                b: 0,
            }],
            constants: vec![1000.0, 2000.0],
            variables: vec![1.0, 2.0],
        };
        append_shot(
            (&mut requests, &mut expected),
            &racket,
            shape,
            &ball,
            5000.0,
            &[3000.0, 4000.0],
            false,
        );
    }
    let shape = Shape {
        code_lines: 1,
        constants: 1,
        variables: 1,
    };
    let base = Racket {
        instructions: vec![Instruction {
            op: 0,
            dst: 0,
            a: 100,
            b: 99,
        }],
        constants: vec![1.0],
        variables: vec![2.0],
    };
    for variant in 0..12 {
        let mut racket = base.clone();
        let mut ball = vec![0.0; 99];
        let mut current = vec![5.0];
        let mut previous = 0.0;
        match variant {
            0 => racket.instructions[0].op = 8,
            1 => racket.instructions[0].dst = 1,
            2 => racket.instructions[0].a = 102,
            3 => racket.instructions[0].b = 102,
            4 => {
                ball.push(0.0);
            }
            5 => {
                ball.pop();
            }
            6 => current.clear(),
            7 => current[0] = f64::NAN,
            8 => racket.constants[0] = f64::INFINITY,
            9 => racket.variables[0] = f64::NAN,
            10 => ball[0] = f64::NAN,
            11 => previous = f64::INFINITY,
            _ => unreachable!(),
        }
        for fresh in [false, true] {
            append_shot(
                (&mut requests, &mut expected),
                &racket,
                shape,
                &ball,
                previous,
                &current,
                fresh,
            );
        }
    }
    // Zero instructions/Constants are valid pure-kernel shapes; zero Variables
    // still fail at finalShot, even though outer Micro configuration disallows it.
    for variables in [0, 1] {
        let shape = Shape {
            code_lines: 0,
            constants: 0,
            variables,
        };
        let racket = Racket {
            instructions: vec![],
            constants: vec![],
            variables: vec![1.0; variables],
        };
        append_shot(
            (&mut requests, &mut expected),
            &racket,
            shape,
            &[0.0; 99],
            0.0,
            &vec![3.0; variables],
            false,
        );
    }
    let shot_count = requests.len() - before_shots;

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        root.join("tests/parity/node_modules/typescript").is_dir(),
        "Install the isolated harness first: npm --prefix tests/parity ci --legacy-peer-deps"
    );
    let mut child = Command::new("node")
        .arg(root.join("tests/parity/scripts/felt-oracle.mjs"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("Node.js must be on PATH");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&serde_json::to_vec(&requests).unwrap())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "JavaScript oracle failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let oracle: Value = serde_json::from_slice(&output.stdout).unwrap();
    let actual = oracle["results"].as_array().unwrap();
    assert_eq!(actual.len(), expected.len());
    for (index, (javascript, rust)) in actual.iter().zip(&expected).enumerate() {
        assert_eq!(
            rust, javascript,
            "Exact JavaScript/Rust discrepancy at case {index}: input={}",
            requests[index]
        );
    }
    println!("Live unchanged JS oracle: {normalization_count} normalizations, {operation_count} operator cases, {average_count} averages, {shot_count} shot/validation cases; {} exact matches.", expected.len());
}
