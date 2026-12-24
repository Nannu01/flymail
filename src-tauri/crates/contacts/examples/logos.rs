//! Asks the real services for the logos of the given domains:
//! `cargo run -p flymail-contacts --example logos -- paypal.com polito.it [--save <folder>]`
#![allow(clippy::print_stdout, reason = "a command-line tool")]

use flymail_contacts::avatar::{AvatarFetcher, Lookup};
use flymail_core::settings::AvatarSources;

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let mut domains = Vec::new();
    let mut folder = None;
    while let Some(a) = args.next() {
        if a == "--save" {
            folder = args.next();
        } else {
            domains.push(a);
        }
    }
    let fetcher = AvatarFetcher::new();
    for domain in domains {
        match fetcher.brand(&domain, AvatarSources::default()).await {
            Lookup::Found { source, webp } => {
                println!("{domain}: {} ({} byte)", source.as_str(), webp.len());
                if let Some(folder) = &folder {
                    let path = std::path::Path::new(folder).join(format!("{domain}.webp"));
                    if let Err(e) = std::fs::write(&path, &webp) {
                        println!("  not saved: {e}");
                    }
                }
            }
            Lookup::None => println!("{domain}: none"),
            Lookup::Unavailable => println!("{domain}: unavailable"),
        }
    }
}
