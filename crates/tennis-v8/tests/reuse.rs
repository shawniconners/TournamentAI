use tournamentai_felt_v1::execute_felt_shot;
use tournamentai_tennis_v8::*;
#[test]
fn shared_match_scratch_matches_checked_runner_with_persistent_variables() {
    let shape = Shape {
        code_lines: 1,
        constants: 1,
        variables: 1,
    };
    let r = Racket {
        instructions: vec![Instruction {
            op: 0,
            dst: 0,
            a: 99,
            b: 100,
        }],
        constants: vec![1.],
        variables: vec![0.],
    };
    let mut a = [r.clone(), r.clone()];
    let mut b = a.clone();
    let mut scratch = FeltScratch::default();
    for i in 0..2000 {
        let mut ball = [0.; 100];
        ball[99] = if i % 3 == 0 { 0. } else { 10. };
        let server = if i % 2 == 0 { Side::Zero } else { Side::One };
        let expected = play_point_with(
            &mut a,
            shape,
            &ball,
            server,
            PointOptions::default(),
            &mut |r, s, b, p, v| {
                execute_felt_shot(r, s, b, p, v).map_err(|e| TennisError(e.to_string()))
            },
        )
        .unwrap();
        let actual = play_point_reusing(&mut b, shape, &ball, server, &mut scratch).unwrap();
        assert_eq!(actual, expected);
        assert_eq!(a, b);
    }
    b[0].instructions[0].op = 255;
    a[0].instructions[0].op = 255;
    let before = b[0].variables.clone();
    assert_eq!(
        play_point_reusing(&mut b, shape, &[0.; 100], Side::Zero, &mut scratch)
            .unwrap()
            .reason,
        PointReason::RuntimeError
    );
    assert_eq!(b[0].variables, before);
}
