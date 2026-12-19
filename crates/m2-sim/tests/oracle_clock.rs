//! Differential check against 1,000 quants recorded from the original game
//! (oracle_tick.json): for each frame, the quant length and the game-time
//! advance must match exactly.

use m2_sim::clock::QuantControl;

#[test]
fn matches_recorded_quants() {
    let doc: serde_json::Value = serde_json::from_str(include_str!("oracle_tick.json")).unwrap();
    let rows = doc["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 1000);
    let mut c = QuantControl::default();
    for (i, r) in rows.iter().enumerate() {
        let r: Vec<f64> = r.as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        c.speed = r[3] as f32;
        c.delta_quants(r[0] as i32);
        assert_eq!(c.quant_ms, r[1] as i32, "row {i}: quant");
        assert_eq!(c.next_quant(), r[2] as u32, "row {i}: advance");
    }
}
