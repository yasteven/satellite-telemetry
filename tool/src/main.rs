use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    time::{SystemTime, UNIX_EPOCH},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const IMAGE: &str = "satellite-telemetry:demo";

fn run(command: &mut Command) -> Result<()> {
    println!("$ {command:?}");
    let status = command.status()?;
    if !status.success() {
        return Err(format!("Command exited with {status}").into());
    }
    Ok(())
}

fn cargo(root: &Path, args: &[&str]) -> Result<()> {
    run(Command::new("cargo").current_dir(root).args(args))
}

fn npm(root: &Path, args: &[&str]) -> Result<()> {
    run(Command::new("npm")
        .current_dir(root.join("frontend"))
        .args(args))
}

fn api(root: &Path, method: &str, path: &str, body: Option<&str>) -> Result<()> {
    let base = std::env::var("API_URL").unwrap_or_else(|_| "http://127.0.0.1:8080".into());
    let mut command = Command::new("curl");
    command.current_dir(root).args([
        "--fail-with-body",
        "--silent",
        "--show-error",
        "--max-time",
        "10",
        "--request",
        method,
    ]);
    if let Some(body) = body {
        command.args(["--header", "Content-Type: application/json", "--data", body]);
    }
    command.arg(format!("{}{path}", base.trim_end_matches('/')));
    run(&mut command)?;
    println!();
    Ok(())
}

fn export_source(root: &Path) -> Result<()> {
    // An allowlist prevents accidentally including credentials or build outputs.
    // Symlinks are skipped even if they have a source-looking extension.
    fn collect(root: &Path, dir: &Path, paths: &mut Vec<PathBuf>) -> Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let kind = entry.file_type()?;
            if kind.is_symlink()
                || name.starts_with('.')
                || [
                    "target",
                    "info",
                    "node_modules",
                    "dist",
                    "test-results",
                    "playwright-report",
                ]
                .contains(&name.as_str())
            {
                continue;
            }
            if ["secret", "credential", "private_key", "token"]
                .iter()
                .any(|word| name.to_ascii_lowercase().contains(word))
            {
                continue;
            }
            if kind.is_dir() {
                collect(root, &path, paths)?;
            } else if matches!(
                path.extension().and_then(|x| x.to_str()),
                Some(
                    "rs" | "toml"
                        | "md"
                        | "sh"
                        | "yaml"
                        | "yml"
                        | "csv"
                        | "ts"
                        | "tsx"
                        | "css"
                        | "html"
                )
            ) || ["Cargo.lock", "Dockerfile"].contains(&name.as_str())
                || (name.ends_with(".json") && name != "land.json" && name != "package-lock.json")
            {
                paths.push(path.strip_prefix(root)?.to_path_buf());
            }
        }
        Ok(())
    }
    let mut paths = Vec::new();
    collect(root, root, &mut paths)?;
    for name in [
        ".gitignore",
        ".dockerignore",
        "frontend/.prettierrc.json",
        "frontend/.prettierignore",
    ] {
        let path = root.join(name);
        if path.is_file() && !fs::symlink_metadata(&path)?.file_type().is_symlink() {
            paths.push(name.into());
        }
    }
    paths.sort();
    let mut dump = String::from("Satellite telemetry source snapshot\n");
    for path in paths {
        dump += &format!(
            "\n////////////////////////////////////////////////////////////////\n// FILE: ./{}\n////////////////////////////////////////////////////////////////\n\n{}\n",
            path.display(),
            fs::read_to_string(root.join(&path))?
        );
    }
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    fs::create_dir_all(root.join("info"))?;
    let output = root
        .join("info")
        .join(format!("cat_all_satellite_{stamp}.txt"));
    fs::write(&output, dump)?;
    println!("Source dump: {}", output.display());
    Ok(())
}

fn help() {
    println!(
        "Satellite telemetry developer tool\n\
        ./run.sh                         interactive menu\n\
        ./run.sh setup                    install locked frontend dependencies\n\
        ./run.sh build                    backend + frontend debug build\n\
        ./run.sh release                  backend release + frontend build\n\
        ./run.sh demo                     build frontend and run archive demo\n\
        ./run.sh run                      run API; optional feed comes from env\n\
        ./run.sh live                     run API with CelesTrak stations\n\
        ./run.sh web-dev                  Vite development UI on :5173\n\
        ./run.sh web-build                build static frontend\n\
        ./run.sh web-test                 frontend component/unit tests\n\
        ./run.sh e2e                      build app and run browser tests\n\
        ./run.sh check                    formatting, compiler, tests + UI build\n\
        ./run.sh test                     backend, tool and frontend tests\n\
        ./run.sh fmt                      format backend and tool\n\
        ./run.sh lint                     strict Clippy (requires component)\n\
        ./run.sh health                   query running API\n\
        ./run.sh list                     list stored telemetry\n\
        ./run.sh satellites               list loaded real satellites\n\
        ./run.sh scene                    show browser scene data\n\
        ./run.sh seed                     add three synthetic DEMO entries\n\
        ./run.sh sample 25544             record one predicted satellite state\n\
        ./run.sh docker-build             build Alpine image with Docker\n\
        ./run.sh docker-run               run image on localhost:8080\n\
        ./run.sh export-source            write timestamped dump under info/\n\
        Aliases: b=build, r=run, c=check, t=test, e=export-source\n\
        Environment: API_URL, CONTAINER_ENGINE=docker|podman, SATELLITE_FEED"
    );
}

fn menu(root: &Path) -> Result<()> {
    loop {
        println!(
            "\n[d] Archive demo  [b] Build  [r] Run API  [l] Live satellites\n[w] Web dev  [c] Check  [t] Test  [e] Export source  [h] Help  [q] Quit"
        );
        print!("> ");
        io::stdout().flush()?;
        let mut line = String::new();
        if io::stdin().read_line(&mut line)? == 0 {
            return Ok(());
        }
        let command = match line.trim() {
            "q" => return Ok(()),
            "l" => "live",
            "d" => "demo",
            "w" => "web-dev",
            "s" => "seed",
            "h" => "help",
            other => other,
        };
        if command.is_empty() {
            continue;
        }
        if let Err(error) = dispatch(root, &[command.to_owned()]) {
            eprintln!("ERROR: {error}");
        }
    }
}

fn dispatch(root: &Path, args: &[String]) -> Result<()> {
    let command = args.first().map(String::as_str).unwrap_or("menu");
    if command != "sample" && args.len() > 1 {
        return Err("Unexpected arguments; use ./run.sh help".into());
    }
    match command {
        "menu" => menu(root),
        "help" | "--help" | "-h" => {
            help();
            Ok(())
        }
        "setup" => npm(root, &["ci"]),
        "b" | "build" => {
            cargo(root, &["build", "--locked"])?;
            npm(root, &["run", "build"])
        }
        "release" => {
            cargo(root, &["build", "--locked", "--release"])?;
            npm(root, &["run", "build"])
        }
        "demo" => {
            npm(root, &["run", "build"])?;
            run(Command::new("cargo")
                .current_dir(root)
                .args(["run", "--locked", "--bin", "satellite-telemetry"])
                .env("SATELLITE_FEED", "demo")
                .env_remove("SATELLITE_CSV"))
        }
        "web-dev" => npm(root, &["run", "dev"]),
        "web-build" => npm(root, &["run", "build"]),
        "web-test" => npm(root, &["test"]),
        "e2e" => {
            dispatch(root, &["build".into()])?;
            npm(root, &["run", "test:e2e"])
        }
        "r" | "run" => cargo(root, &["run", "--locked", "--bin", "satellite-telemetry"]),
        "live" => run(Command::new("cargo")
            .current_dir(root)
            .args(["run", "--locked", "--bin", "satellite-telemetry"])
            .env("SATELLITE_FEED", "stations")
            .env_remove("SATELLITE_CSV")),
        "fmt" => {
            cargo(root, &["fmt", "--all"])?;
            cargo(root, &["fmt", "--manifest-path", "tool/Cargo.toml"])?;
            npm(root, &["run", "format"])
        }
        "t" | "test" => {
            cargo(root, &["test", "--locked"])?;
            cargo(
                root,
                &["test", "--locked", "--manifest-path", "tool/Cargo.toml"],
            )?;
            npm(root, &["test"])
        }
        "c" | "check" => {
            cargo(root, &["fmt", "--all", "--", "--check"])?;
            cargo(
                root,
                &["fmt", "--manifest-path", "tool/Cargo.toml", "--", "--check"],
            )?;
            cargo(root, &["check", "--locked", "--all-targets"])?;
            npm(root, &["run", "format:check"])?;
            dispatch(root, &["test".into()])?;
            npm(root, &["run", "build"])
        }
        "lint" => {
            cargo(
                root,
                &[
                    "clippy",
                    "--locked",
                    "--all-targets",
                    "--",
                    "-D",
                    "warnings",
                ],
            )?;
            cargo(
                root,
                &[
                    "clippy",
                    "--locked",
                    "--manifest-path",
                    "tool/Cargo.toml",
                    "--all-targets",
                    "--",
                    "-D",
                    "warnings",
                ],
            )
        }
        "health" => api(root, "GET", "/health", None),
        "list" => api(root, "GET", "/telemetry", None),
        "satellites" => api(root, "GET", "/satellites", None),
        "scene" => api(root, "GET", "/scene", None),
        "sample" => {
            if args.len() != 2 {
                return Err("Usage: ./run.sh sample <NORAD catalog number>".into());
            }
            let id: u64 = args[1].parse()?;
            if id == 0 {
                return Err("NORAD catalog number must be positive".into());
            }
            api(root, "POST", &format!("/satellites/{id}/sample"), None)
        }
        "seed" => {
            for body in [
                r#"{"satelliteId":"DEMO-001","timestamp":"2026-12-04T12:00:00Z","altitude":420,"velocity":7.66,"status":"healthy"}"#,
                r#"{"satelliteId":"DEMO-002","timestamp":"2026-12-04T12:01:00Z","altitude":550,"velocity":7.59,"status":"critical"}"#,
                r#"{"satelliteId":"DEMO-001","timestamp":"2026-12-04T12:02:00Z","altitude":421,"velocity":7.65,"status":"healthy"}"#,
            ] {
                api(root, "POST", "/telemetry", Some(body))?;
            }
            Ok(())
        }
        "docker-build" => {
            let engine = std::env::var("CONTAINER_ENGINE").unwrap_or_else(|_| "docker".into());
            run(Command::new(engine)
                .current_dir(root)
                .args(["build", "--tag", IMAGE, "."]))
        }
        "docker-run" => {
            let engine = std::env::var("CONTAINER_ENGINE").unwrap_or_else(|_| "docker".into());
            let feed = std::env::var("SATELLITE_FEED").unwrap_or_else(|_| "demo".into());
            run(Command::new(engine).current_dir(root).args([
                "run",
                "--rm",
                "--init",
                "--publish",
                "127.0.0.1:8080:8080",
                "--env",
                &format!("SATELLITE_FEED={feed}"),
                IMAGE,
            ]))
        }
        "e" | "export-source" => export_source(root),
        other => Err(format!("Unknown operation {other}; use ./run.sh help").into()),
    }
}

fn main() -> ExitCode {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("tool directory is inside project root");
    let args: Vec<_> = std::env::args().skip(1).collect();
    match dispatch(root, &args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("ERROR: {error}");
            ExitCode::FAILURE
        }
    }
}
