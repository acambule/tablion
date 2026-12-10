//! Lists the drives of this machine: `cargo run -p kit-volumes --example list`.
fn main() {
    for v in kit_volumes::Scanner::new().scan(true).unwrap_or_default() {
        println!(
            "{:?} {:?} {:?} {:?} {:?}",
            v.kind,
            v.name(),
            v.point,
            v.device,
            v.label
        );
    }
}
