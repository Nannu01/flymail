//! Autodiscovery against the real network, for the acceptance criteria of phase 4. Run with
//! `cargo test -p flymail-mail --test discover_real -- --ignored --nocapture`.
//! Only the domains are looked up: the names before the `@` are made up and stay here.
#![allow(clippy::unwrap_used, clippy::print_stdout, reason = "manual test")]

use flymail_mail::discover::discover;

#[tokio::test]
#[ignore = "needs the network"]
async fn finds_the_servers_of_real_domains() {
    let http = flymail_net::http_client();
    for (address, imap, smtp) in [
        ("prova@tim.it", "tim.it", "tim.it"),
        ("prova@fastmail.com", "fastmail.com", "fastmail.com"),
        ("prova@libero.it", "libero.it", "libero.it"),
        ("prova@studenti.polito.it", "polito.it", "polito.it"),
    ] {
        let d = discover(&http, address).await.unwrap();
        let show = |s: &flymail_core::server::ServerConfig| {
            format!("{}:{} {:?}", s.host, s.port, s.security)
        };
        println!(
            "{address}: {:?} {:?} {:?}",
            d.source,
            d.imap.as_ref().map(show),
            d.smtp.as_ref().map(show)
        );
        assert!(d.imap.unwrap().host.ends_with(imap), "{address}");
        assert!(d.smtp.unwrap().host.ends_with(smtp), "{address}");
    }
    assert!(discover(&http, "prova@gmail.com").await.unwrap().google);
}
