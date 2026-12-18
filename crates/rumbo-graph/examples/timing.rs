//! Measures how long it takes to read a repository and lay out its graph.
//!
//! `cargo run --release -p rumbo-graph --example timing -- <path-to-repo>`

use std::time::Instant;

fn main() {
    let path = std::env::args_os()
        .nth(1)
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| ".".into());
    let start = Instant::now();
    let repo = match rumbo_core::read::load(&path) {
        Ok(repo) => repo,
        Err(e) => {
            eprintln!("could not read the repository: {e}");
            std::process::exit(1);
        }
    };
    let read = start.elapsed();
    let graph = rumbo_graph::Graph::new(&repo, &Default::default());
    let layout = start.elapsed() - read;
    let items = graph.items(&Default::default()).len();
    println!(
        "{} commits, {} refs, {} changes; {} rows, {} items, {} lanes",
        repo.commits.len(),
        repo.refs.len(),
        repo.changes.len(),
        graph.rows.len(),
        items,
        graph.lanes_used
    );
    println!(
        "read {:.0} ms, layout {:.0} ms, total {:.0} ms",
        read.as_secs_f64() * 1000.0,
        layout.as_secs_f64() * 1000.0,
        start.elapsed().as_secs_f64() * 1000.0
    );
}
