//! Spike S4 baseline: same printing work, no argument parser.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    println!("{args:?}");
}
