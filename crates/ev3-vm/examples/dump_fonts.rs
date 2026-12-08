//! Prints EV3 Studio's own fallback fonts (normal, bold, large) as JSON:
//! `[{"w": 8, "h": 9, "bits": "<hex>"}, ...]`. Used by tools/fish_duel_dx/webpage.py.

fn main() {
    let fonts: Vec<String> = (0..3)
        .map(|i| {
            let (w, h, bits) = ev3_vm::fallback_bitmap(i);
            let hex: String = bits.iter().map(|b| format!("{b:02x}")).collect();
            format!("{{\"w\": {w}, \"h\": {h}, \"bits\": \"{hex}\"}}")
        })
        .collect();
    println!("[{}]", fonts.join(", "));
}
