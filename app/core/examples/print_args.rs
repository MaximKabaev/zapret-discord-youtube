//! Print the winws2 arguments a strategy gets (same as the service binPath), for debugging.
//! Usage: cargo run --example print_args -- <zapret root> "general (ALT11)"
use zapret_core::{settings, strategy};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let root = std::path::PathBuf::from(&a[1]);
    let def = strategy::discover(&root).into_iter().find(|d| d.id == a[2]).expect("strategy not found");
    let (m, t, u) = settings::read_game_filter(&root);
    let ctx = strategy::ArgContext::new(m, &t, &u, false, settings::read_youtube_ws(&root), None);
    println!("{}", strategy::build_args(def.template.as_ref().unwrap(), &ctx));
}
