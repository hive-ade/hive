//! `hive-plugins`: [`run`] on the process's own input and output.

use hive_plugins::cli::{limit_memory, run};
use hive_plugins::fetch::Fetcher;
use hive_plugins::serve::Link;

fn main() -> std::process::ExitCode {
    let link = Link::new(std::io::stdin(), std::io::stdout());
    let args = std::env::args_os().collect();
    let code = run(
        args,
        link,
        &mut std::io::stderr(),
        (limit_memory, &Fetcher::default()),
    );
    std::process::ExitCode::from(code)
}
