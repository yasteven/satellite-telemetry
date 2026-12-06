use sat_tel_bench::{
    cli::{Config, HELP},
    runner,
};
use std::{
    process::ExitCode,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
fn main() -> ExitCode {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.iter().any(|v| v == "--help" || v == "-h") {
        print!("{HELP}");
        return ExitCode::SUCCESS;
    }
    if cfg!(debug_assertions) {
        eprintln!(
            "Use ./run.sh bench-lan or cargo run --release --manifest-path bench/Cargo.toml -- ...; debug builds are not valid performance measurements."
        );
        return ExitCode::FAILURE;
    }
    let config = match Config::parse(&args) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}\n\n{HELP}");
            return ExitCode::from(2);
        }
    };
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(config.threads)
        .thread_name("sat-tel-load")
        .enable_all()
        .build()
        .expect("native runtime");
    let result = runtime.block_on(async move {
        let stop = Arc::new(AtomicBool::new(false));
        let signal = stop.clone();
        tokio::spawn(async move {
            if tokio::signal::ctrl_c().await.is_ok() {
                signal.store(true, Ordering::Relaxed);
                eprintln!("Stopping new requests; draining and cleaning up...");
            }
        });
        runner::run(config, stop).await
    });
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("Benchmark failed: {e}");
            ExitCode::FAILURE
        }
    }
}
