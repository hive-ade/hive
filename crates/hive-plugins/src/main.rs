//! `hive-plugins`: [`hive_plugins::cli::run`] on the process's own input and output.

use hive_plugins::serve::Link;

fn main() -> std::process::ExitCode {
    let link = Link::new(std::io::stdin(), std::io::stdout());
    let code = hive_plugins::cli::run(std::env::args_os().collect(), link, &mut std::io::stderr());
    std::process::ExitCode::from(code)
}
