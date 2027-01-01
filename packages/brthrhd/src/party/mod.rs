//! Friends, parties, chat and each other's worlds, on the BRTHRHD party server

pub mod activity;
mod client;
mod mojang;
mod tunnel;
mod types;
mod upnp;
mod view;

pub use client::{Client, Done, Refusal, check_server};
pub use types::*;
pub use view::{Event, Notice, Status, View};

use std::time::Duration;

fn socket_client() -> Result<reqwest::Client, reqwest::Error> {
    oneclient_net::install_crypto_provider();
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .tcp_keepalive(Some(Duration::from_secs(15)))
        .tcp_nodelay(true)
        .http1_only()
        .tls_backend_rustls()
        .user_agent(concat!("Brthrhd-Reincarnated/", env!("CARGO_PKG_VERSION")))
        .no_hickory_dns()
        .build()
}
