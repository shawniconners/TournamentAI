use crate::*;
use tournamentai_felt_v1::{execute_felt_shot_reusing, felt_num};

pub fn play_point(
    rackets: &mut [Racket; 2],
    shape: Shape,
    values: &[f64],
    server: Side,
) -> Result<PointResult, TennisError> {
    play_point_reusing(rackets, shape, values, server, &mut FeltScratch::default())
}
pub fn play_point_reusing(
    rackets: &mut [Racket; 2],
    shape: Shape,
    values: &[f64],
    server: Side,
    scratch: &mut FeltScratch,
) -> Result<PointResult, TennisError> {
    play_point_with(rackets, shape, values, server, &mut |r, s, b, p, v| {
        execute_felt_shot_reusing(r, s, b, p, v, scratch).map_err(error)
    })
}
/// A runner sees immutable inputs. Its successful output is normalized and
/// committed atomically before the hit/error decision; invalid output never writes.
pub fn play_point_with<F>(
    rackets: &mut [Racket; 2],
    shape: Shape,
    values: &[f64],
    server: Side,
    runner: &mut F,
) -> Result<PointResult, TennisError>
where
    F: FnMut(&Racket, Shape, &[f64], f64, &[f64]) -> Result<Shot, TennisError>,
{
    if values.len() != 100 || values.iter().any(|v| !v.is_finite()) {
        return Err(error("Invalid tournament Ball."));
    }
    let visible: Vec<_> = values[..99].iter().copied().map(felt_num).collect();
    let target = felt_num(values[99]);
    let mut vars = rackets.each_ref().map(|r| {
        r.variables
            .iter()
            .copied()
            .map(felt_num)
            .collect::<Vec<_>>()
    });
    let mut side = server;
    let mut previous = 0.;
    let mut previous_error = f64::INFINITY;
    // Accepted errors strictly decrease over a finite set of float32 predictions.
    // Fewer than 2^32 distinct predictions can be accepted; u64 cannot overflow.
    let mut shots = 0u64;
    loop {
        if tournamentai_execution_control::cancelled() {
            return Err(error("execution interrupted"));
        }
        shots += 1;
        let k = side.index();
        let result = runner(&rackets[k], shape, &visible, previous, &vars[k]);
        let out = match result {
            Ok(out)
                if out.shot.is_finite()
                    && out.variables.len() == shape.variables
                    && out.variables.iter().all(|v| v.is_finite()) =>
            {
                out
            }
            _ => {
                return Ok(PointResult {
                    winner: side.other(),
                    reason: PointReason::RuntimeError,
                    shots,
                })
            }
        };
        vars[k] = out.variables.into_iter().map(felt_num).collect();
        let shot = felt_num(out.shot);
        rackets[k].variables.clone_from(&vars[k]);
        let error = (shot - target).abs();
        if shot == target {
            return Ok(PointResult {
                winner: side,
                reason: if shots == 1 {
                    PointReason::Ace
                } else {
                    PointReason::Winner
                },
                shots,
            });
        }
        if shots > 1 && error >= previous_error {
            return Ok(PointResult {
                winner: side.other(),
                reason: PointReason::ReturnError,
                shots,
            });
        }
        previous = shot;
        previous_error = error;
        side = side.other();
    }
}

#[cfg(test)]
mod cancellation_tests {
    use super::*;
    #[test]
    fn cancellation_mid_rally_is_an_operational_error_not_a_point() {
        use std::sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let empty = Racket {
            instructions: vec![],
            constants: vec![],
            variables: vec![0.],
        };
        let mut rackets = [empty.clone(), empty];
        let mut shots = 0;
        let result = tournamentai_execution_control::scoped(cancel, || {
            play_point_with(
                &mut rackets,
                Shape {
                    code_lines: 1,
                    constants: 1,
                    variables: 1,
                },
                &[0.; 100],
                Side::Zero,
                &mut |_, _, _, _, _| {
                    shots += 1;
                    if shots == 3 {
                        flag.store(true, Ordering::Release);
                    }
                    Ok(Shot {
                        shot: 100. - shots as f64,
                        variables: vec![0.],
                    })
                },
            )
        });
        assert!(result.is_err());
        assert_eq!(shots, 3);
    }
}
