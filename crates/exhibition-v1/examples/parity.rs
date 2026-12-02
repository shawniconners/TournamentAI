use std::io::{Read, Write};
fn main() {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).unwrap();
    let cases: Vec<serde_json::Value> = serde_json::from_str(&input).unwrap();
    let results:Vec<_>=cases.iter().map(|v|match tournamentai_exhibition_v1::score_value(v){Ok(r)=>serde_json::json!({"ok":true,"summary":r,"canonical":tournamentai_exhibition_v1::canonical(&r)}),Err(e)=>serde_json::json!({"ok":false,"error":e})}).collect();
    std::io::stdout()
        .write_all(serde_json::to_string(&results).unwrap().as_bytes())
        .unwrap();
}
