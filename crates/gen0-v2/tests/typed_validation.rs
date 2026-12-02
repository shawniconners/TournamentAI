use tournamentai_gen0_v2::*;
use tournamentai_random_v1::stream;
#[test]
fn native_validation_matches_json_projection_for_valid_and_corrupt_players() {
    let shape = Shape {
        code_lines: 3,
        constants: 2,
        variables: 2,
    };
    let profile = tournamentai_initialization_v1::profile_from_sources(
        &[tournamentai_initialization_v1::InitializationSource {
            hopper_id: "11111111-1111-4111-8111-111111111111".into(),
            value_p95_absolute: 10.,
        }],
        tournamentai_initialization_v1::Shape {
            constants: 2.,
            variables: 2.,
        },
    )
    .unwrap();
    let birth = BirthSpec {
        constant_min: -10.,
        constant_max: 10.,
        variable_min: -10.,
        variable_max: 10.,
        diversity_passes: 7.,
        initialization: profile,
    };
    let base =
        create_initial_player(shape, &birth, "0123456789abcdef0123456789abcdef", 0.).unwrap();
    let special = [
        0.,
        -0.,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        1e-40,
        0.1,
        1.,
        -1.,
        1e308,
    ];
    let mut rng = stream("typed-validation", "step31").unwrap();
    for i in 0..6000 {
        let mut p = base.clone();
        let x = special[rng.uniform_int(special.len() as u64).unwrap() as usize];
        match i % 15 {
            0 => {}
            1 => p.racket.constants[0] = x,
            2 => p.racket.variables[0] = x,
            3 => p.dna[0] = x,
            4 => p.mutation.racket_swap[0] = x,
            5 => p.mutation.racket_replace[0] = x,
            6 => p.mutation.dna_redistribute[0] = x,
            7 => p.racket.instructions[0].op = 255,
            8 => p.racket.instructions[0].dst = usize::MAX,
            9 => p.racket.instructions[0].a = usize::MAX,
            10 => {
                p.racket.instructions.pop();
            }
            11 => {
                p.racket.constants.pop();
            }
            12 => {
                p.racket.variables.pop();
            }
            13 => {
                p.dna.pop();
            }
            _ => {
                p.racket.variables[0] = x;
                p.dna[0] = x;
                p.mutation.racket_replace.clear();
                p.racket.instructions[0].b = usize::MAX;
            }
        }
        assert_eq!(
            validate_player(&p, shape),
            validate_player_value(&player_to_value(&p), shape),
            "case {i}"
        );
    }
    // Invalid shapes still report the same projected-index errors at usize and
    // JavaScript Number boundaries. Avoid structural-count overflow itself.
    for n in [0, 1, 1usize << 53, (1usize << 53) + 1, usize::MAX - 200] {
        let s = Shape {
            code_lines: 3,
            constants: n,
            variables: 2,
        };
        let mut p = base.clone();
        for address in [0, (1usize << 53) - 1, (1usize << 53) + 1, usize::MAX] {
            p.racket.instructions[0].a = address;
            assert_eq!(
                validate_player(&p, s),
                validate_player_value(&player_to_value(&p), s)
            );
        }
    }
}
