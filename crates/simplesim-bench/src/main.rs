//! `simplesim-bench`: runs the benchmark suite. See `simplesim-bench help`.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = simplesim_bench::cli::run(&args, &mut std::io::stdout(), &mut std::io::stderr());
    std::process::exit(code);
}
