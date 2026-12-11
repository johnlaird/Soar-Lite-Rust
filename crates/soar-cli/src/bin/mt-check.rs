//! Prints `soar_core::rand::check_sequence`, compared with the Lean `MT` (phase 1).
fn main() {
    for l in soar_core::rand::check_sequence() {
        println!("{}", l);
    }
}
