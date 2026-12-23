use std::{io::IsTerminal, net::SocketAddr, path::PathBuf};

use anyhow::Context;
use clap::{Parser, Subcommand};
use jmppd::{
    address::Address,
    app::App,
    auth,
    config::{Config, Network, Registration},
    error::Error,
    store::accounts,
};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

/// Reference server for JMPP, a federated messaging protocol over HTTP and JSON.
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Configuration file.
    #[arg(short, long, global = true, env = "JMPP_CONFIG")]
    config: Option<PathBuf>,
    /// Domain of the addresses on this server.
    #[arg(long, global = true, env = "JMPP_DOMAIN")]
    domain: Option<String>,
    /// Address and port to listen on.
    #[arg(long, global = true, env = "JMPP_LISTEN")]
    listen: Option<SocketAddr>,
    /// Where clients and other servers reach this server.
    #[arg(long, global = true, env = "JMPP_PUBLIC_URL")]
    public_url: Option<String>,
    /// Directory for the database and the files.
    #[arg(long, global = true, env = "JMPP_DATA_DIR")]
    data_dir: Option<PathBuf>,
    /// Who may create accounts over HTTP.
    #[arg(long, global = true, env = "JMPP_REGISTRATION")]
    registration: Option<Registration>,
    /// Proxies whose X-Forwarded-For is believed, separated by commas.
    #[arg(long, global = true, env = "JMPP_TRUSTED_PROXIES", value_delimiter = ',', value_parser = network)]
    trusted_proxies: Option<Vec<Network>>,
    #[command(subcommand)]
    command: Option<Command>,
}

fn network(raw: &str) -> Result<Network, String> {
    raw.to_owned().try_into()
}

#[derive(Subcommand)]
enum Command {
    /// Run the server (the default).
    Serve,
    /// Create an account.
    Adduser { name: String },
    /// Change the password of an account and close its sessions.
    Passwd { name: String },
    /// List the accounts.
    Users,
    /// Check the configuration and exit.
    Check,
}

impl Cli {
    fn config(&self) -> anyhow::Result<Config> {
        let mut config = match &self.config {
            Some(path) => Config::load(path)?,
            None => Config::default(),
        };
        macro_rules! overrides {
            ($($field:ident)*) => {
                $(if let Some(value) = &self.$field { config.$field = value.clone(); })*
            };
        }
        overrides!(domain listen public_url data_dir registration);
        if let Some(proxies) = &self.trusted_proxies {
            config.trusted_proxies = proxies.clone();
        }
        config.finish()
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(std::io::stderr().is_terminal())
        .with_writer(std::io::stderr)
        .init();
    let cli = Cli::parse();
    let config = cli.config()?;
    match cli.command.unwrap_or(Command::Serve) {
        Command::Serve => serve(config).await,
        Command::Adduser { name } => {
            let address = Address::user(&name, &config.domain).map_err(plain)?;
            let hash = auth::hash_password(&read_password()?).map_err(plain)?;
            let (app, new) = (App::new(config).await?, address.clone());
            app.write(move |tx| accounts::create(tx, &new, &hash)).await.map_err(plain)?;
            println!("created {address}");
            Ok(())
        }
        Command::Passwd { name } => {
            let address = Address::user(&name, &config.domain).map_err(plain)?;
            let hash = auth::hash_password(&read_password()?).map_err(plain)?;
            let app = App::new(config).await?;
            app.write(move |tx| {
                accounts::ensure(tx, &address)?;
                accounts::set_password(tx, &address, &hash)?;
                accounts::close_others(tx, &address, "")
            })
            .await
            .map_err(plain)?;
            println!("changed; open streams end when the server restarts");
            Ok(())
        }
        Command::Users => {
            let app = App::new(config).await?;
            for address in app.store.read(accounts::list).await.map_err(plain)? {
                println!("{address}");
            }
            Ok(())
        }
        Command::Check => {
            println!("ok: {} at {}", config.domain, config.api());
            Ok(())
        }
    }
}

fn plain(error: Error) -> anyhow::Error {
    anyhow::anyhow!(error.text)
}

/// Asks twice on a terminal and reads one line otherwise.
fn read_password() -> anyhow::Result<String> {
    let password = if std::io::stdin().is_terminal() {
        let password = rpassword::prompt_password("Password: ")?;
        anyhow::ensure!(rpassword::prompt_password("Again: ")? == password, "the passwords differ");
        password
    } else {
        let mut line = String::new();
        std::io::stdin().read_line(&mut line)?;
        line.trim_end_matches(['\r', '\n']).to_owned()
    };
    auth::check_password(&password).map_err(plain)?;
    Ok(password)
}

async fn serve(config: Config) -> anyhow::Result<()> {
    let listener = TcpListener::bind(config.listen)
        .await
        .with_context(|| format!("cannot listen on {}", config.listen))?;
    tracing::info!(domain = config.domain, listen = %config.listen, api = config.api(), "jmppd is up");
    jmppd::serve(App::new(config).await?, listener, shutdown()).await
}

async fn shutdown() {
    let interrupt = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = interrupt => {}
        () = terminate => {}
    }
    tracing::info!("shutting down");
}
