use tournamentai_felt_v1::*;
#[test]
fn scratch_reuse_has_owned_outputs_and_no_state_leak_on_shape_changes_or_errors() {
    let mut scratch = FeltScratch::default();
    let ball = [0.; 99];
    for n in [1, 100, 2, 200, 1] {
        let shape = Shape {
            code_lines: 2,
            constants: n,
            variables: n,
        };
        let racket = Racket {
            instructions: vec![
                Instruction {
                    op: 0,
                    dst: 0,
                    a: 99,
                    b: 99 + n,
                },
                Instruction {
                    op: 2,
                    dst: 0,
                    a: 99 + n,
                    b: 99,
                },
            ],
            constants: vec![2.; n],
            variables: vec![3.; n],
        };
        let a = execute_felt_shot(&racket, shape, &ball, -0., &racket.variables).unwrap();
        let b =
            execute_felt_shot_reusing(&racket, shape, &ball, -0., &racket.variables, &mut scratch)
                .unwrap();
        assert_eq!(a.shot.to_bits(), b.shot.to_bits());
        assert_eq!(
            a.variables.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
            b.variables.iter().map(|x| x.to_bits()).collect::<Vec<_>>()
        );
        let saved = b.clone();
        let mut corrupt = racket.clone();
        corrupt.instructions[0].op = 255;
        assert_eq!(
            execute_felt_shot(&corrupt, shape, &ball, 0., &racket.variables),
            execute_felt_shot_reusing(&corrupt, shape, &ball, 0., &racket.variables, &mut scratch)
        );
        let _ = execute_felt_shot_reusing(&racket, shape, &ball, 0., &vec![5.; n], &mut scratch)
            .unwrap();
        assert_eq!(b, saved);
    }
}
