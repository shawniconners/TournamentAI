#![allow(dead_code)]
use serde_json::{json, Value};
use std::path::PathBuf;
use tournamentai_gen0_v2::{canonical_player, player_fingerprint, player_to_value};
use tournamentai_micro_league_v2::*;
pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}
pub fn encode(v: Value) -> Value {
    match v {
        Value::Number(n) => json!({"$f64":format!("{:016x}",n.as_f64().unwrap().to_bits())}),
        Value::Array(a) => Value::Array(a.into_iter().map(encode).collect()),
        Value::Object(o) => Value::Object(o.into_iter().map(|(k, v)| (k, encode(v))).collect()),
        v => v,
    }
}
pub fn saved_player(p: &tournamentai_gen0_v2::Player) -> Value {
    json!({"player":encode(player_to_value(p)),"canonicalPlayer":canonical_player(p),"fingerprint":player_fingerprint(p),"constantsBits32":p.racket.constants.iter().map(|x|format!("{:08x}",(*x as f32).to_bits())).collect::<Vec<_>>(),"variablesBits32":p.racket.variables.iter().map(|x|format!("{:08x}",(*x as f32).to_bits())).collect::<Vec<_>>()})
}
pub fn saved(s: &Slot) -> Value {
    let mut v = saved_player(&s.player);
    v["identity"] = json!(s.identity.to_string());
    v
}
pub fn event_value(e: Event<'_>, shape: tournamentai_gen0_v2::Shape) -> Value {
    match e {
        Event::MatchBefore { id, stage, players } => {
            json!({"type":"matchBefore","id":id,"stage":stage,"players":players.map(saved)})
        }
        Event::MatchAfter {
            id,
            stage,
            players,
            result,
        } => {
            json!({"type":"matchAfter","id":id,"stage":stage,"players":players.map(saved),"result":encode(serde_json::to_value(result).unwrap())})
        }
        Event::Reproduction {
            key,
            winner,
            loser,
            child,
        } => {
            let inherited = tournamentai_reproduction_v2::inherit(
                &winner.player,
                &loser.player,
                shape,
                key,
                tournamentai_reproduction_v2::Version::V2,
            )
            .unwrap();
            json!({"type":"reproduction","key":key,"winner":saved_player(&winner.player),"loser":saved_player(&loser.player),"inherited":saved_player(&inherited),"child":saved_player(&child.player)})
        }
        Event::Cycle { cycle, players } => {
            json!({"type":"cycle","cycle":cycle,"players":players.map(saved)})
        }
    }
}
pub fn synthetic(cycles: u64, seed: &str, l: usize, c: usize, v: usize, diversity: u64) -> Value {
    let id = "11111111-1111-4111-8111-111111111111";
    let init = tournamentai_initialization_v1::profile_from_sources(
        &[tournamentai_initialization_v1::InitializationSource {
            hopper_id: id.into(),
            value_p95_absolute: 10.,
        }],
        tournamentai_initialization_v1::Shape {
            constants: c as f64,
            variables: v as f64,
        },
    )
    .unwrap();
    let balls = |stage: &str| {
        (0..2).map(|i|json!({"id":format!("{stage}-{i}"),"stage":stage,"values":(0..100).map(|j|if j==99{if stage=="practice"{[2.5,-1.25][i]}else{[17.,-3.5][i]}}else{(((j*7+i*3+if stage=="practice"{1}else{5})%19)as f64-9.)/4.}).collect::<Vec<_>>()})).collect::<Vec<_>>()
    };
    let practice = balls("practice");
    let championship = balls("championship");
    json!({"version":MICRO_VERSION,"config":{"hopperId":id,"shape":{"codeLines":l,"constants":c,"variables":v},"cycles":cycles,"seed":seed,"diversityPasses":diversity},"birth":{"constantMin":-10,"constantMax":10,"variableMin":-10,"variableMax":10,"diversityPasses":diversity,"initialization":init},"source":{"hopperId":id,"name":"Synthetic test only","sourceSha256":tournamentai_gen0_v2::sha256("synthetic-v1"),"practiceSha256":tournamentai_gen0_v2::sha256(&canonical(&json!(practice))),"championshipSha256":tournamentai_gen0_v2::sha256(&canonical(&json!(championship)))},"practice":{"id":id,"balls":practice},"championship":{"id":id,"balls":championship}})
}
