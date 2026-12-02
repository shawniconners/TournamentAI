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
