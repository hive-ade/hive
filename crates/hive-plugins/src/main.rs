//! `hive-plugins`: [`hive_plugins::cli::run`] on the process's own input and output.

fn main() -> std::process::ExitCode {
    let (input, output) = (std::io::stdin(), std::io::stdout());
    let code = hive_plugins::cli::run(std::env::args_os(), input, output, &mut std::io::stderr());
    std::process::ExitCode::from(code)
}
