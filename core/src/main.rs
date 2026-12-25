use anyhow::{Context, Result};
use campfire_core::*;
fn main() -> Result<()> {
    let mut s = Store::open_default()?;
    for warning in &s.warnings {
        eprintln!("{warning}");
    }
    let args: Vec<_> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).context("Missing argument");
    match args.first().map(String::as_str).unwrap_or("list") {
        "import" => println!("Imported {}", s.import(std::path::Path::new(arg(1)?))?),
        "scan" => println!("Captured {}", s.scan()?),
        "watch" => loop {
            s.refresh_installation();
            if s.game.is_none() {
                eprintln!("Waiting for Slay the Spire. Choose File → Locate Game… in Campfire.");
                std::thread::sleep(std::time::Duration::from_secs(10));
                continue;
            }
            match s.scan() {
                Ok(n) if n > 0 => println!("Captured {n}"),
                Err(e) => eprintln!("{e:#}"),
                _ => (),
            }
            std::thread::sleep(std::time::Duration::from_millis(600))
        },
        "list" | "cleared" => {
            let query = args.get(1).map_or("", String::as_str).trim().to_lowercase();
            let cleared = args.first().is_some_and(|a| a == "cleared");
            for p in &s.book.points {
                if s.book.matches_query(p, &query, cleared) {
                    println!(
                        "{}   {}   {}   {}   {}",
                        p.id,
                        p.title(),
                        p.room(),
                        p.when(),
                        s.book.label(p)
                    )
                }
            }
        }
        "label" => {
            s.edit(&[arg(1)?.clone()], Some(arg(2)?), None, false)?;
        }
        "clear" | "recover" => {
            s.edit(&[arg(1)?.clone()], None, Some(args[0] == "clear"), false)?;
        }
        "restore" if args.get(2).is_some_and(|v| v == "--confirm") => s.restore(arg(1)?)?,
        _ => anyhow::bail!(
            "list [query] | cleared | label ID TEXT | clear ID | recover ID | import DIRECTORY | scan | watch | restore ID --confirm"
        ),
    }
    Ok(())
}
