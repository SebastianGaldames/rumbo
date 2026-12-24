//! Reads (never changes) a connected Jira site and prints what Rumbo would
//! show: `cargo run -p rumbo-core --example jira_read -- <site> <email> [PROJECT...]`.
//! The token is the one Rumbo keeps in the system's credential store.

use rumbo_core::jira::Login;

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(site), Some(email)) = (args.next(), args.next()) else {
        eprintln!("usage: jira_read <https://site.atlassian.net> <email>");
        return;
    };
    let login = Login {
        site,
        email,
        projects: args.collect(),
    };
    match login.my_cards() {
        Ok(cards) => println!("my cards: {}", cards.len()),
        Err(e) => println!("my cards failed: {e}"),
    }
    for p in &login.projects {
        println!("last number of {p}: {:?}", login.last_number(p));
    }
    let boards = match login.boards() {
        Ok(b) => b,
        Err(e) => return println!("boards failed: {e}"),
    };
    for board in boards {
        println!("{board:?}");
        match login.board_cards(&board) {
            Ok(b) => {
                for c in &b.columns {
                    println!("  {} {:?}: {} cards", c.name, c.statuses, c.cards.len());
                }
            }
            Err(e) => println!("  failed: {e}"),
        }
    }
}
