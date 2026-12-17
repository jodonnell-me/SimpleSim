//! Headless SimpleSim command line. The work is done in the library (`src/lib.rs`).

fn main() {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let stdout = std::io::stdout();
    let stderr = std::io::stderr();
    let code = simplesim_cli::run(&args, &mut stdout.lock(), &mut stderr.lock());
    std::process::exit(code);
}
