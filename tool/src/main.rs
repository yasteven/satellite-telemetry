use std::{
    fs,
    io::{self, Write},
    net::TcpListener,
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

fn python(root: &Path, args: &[&str]) -> Result<()> {
    let executable = root.join(".venv/bin/python");
    if !executable.exists() {
        return Err("Run ./run.sh python-setup first".into());
    }
    run(Command::new(executable)
        .current_dir(root)
        .env("PYTHONPATH", root.join("python_backend"))
        .args(args))
}
fn mk_command(root: &Path) -> Command {
    let mut command = Command::new("minikube");
    command.current_dir(root).args([
        "-p",
        &std::env::var("MINIKUBE_PROFILE").unwrap_or_else(|_| "sat-tel".into()),
    ]);
    command
}
fn mk(root: &Path, args: &[&str]) -> Result<()> {
    run(mk_command(root).args(args))
}

const MINIKUBE_IMAGES: [(&str, &str, Option<&str>); 5] = [
    ("rust", "Dockerfile", Some("telemetry")),
    ("recorder", "Dockerfile", Some("recorder")),
    ("python", "python_backend/Dockerfile", None),
    ("gateway", "deploy/gateway.Dockerfile", None),
    ("rig", "test_rig/Dockerfile", None),
];

fn require_minikube_images(root: &Path, images: &[&str]) -> Result<()> {
    let mut command = mk_command(root);
    command.args(["image", "ls", "--format=short"]);
    println!("$ {command:?}");
    let output = command.output()?;
    if !output.status.success() {
        return Err(format!(
            "Cannot check Minikube images: {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )
        .into());
    }
    let listing = String::from_utf8(output.stdout)?;
    let missing: Vec<_> = images
        .iter()
        .filter(|image| {
            !listing.lines().any(|line| {
                let name = line.trim();
                name == **image || name == format!("docker.io/library/{image}")
            })
        })
        .copied()
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "Missing Minikube images: {}. Run ./run.sh minikube-build before deploying.",
            missing.join(", ")
        )
        .into());
    }
    Ok(())
}

fn minikube_build(root: &Path, selected: &[String]) -> Result<()> {
    // Validate the whole selection before building anything.
    for name in selected {
        if !MINIKUBE_IMAGES.iter().any(|(app, _, _)| app == name) {
            return Err(format!(
                "Unknown image {name}; choose rust, recorder, python, gateway or rig"
            )
            .into());
        }
    }
    for (app, file, target) in MINIKUBE_IMAGES {
        if !selected.is_empty() && !selected.iter().any(|name| name == app) {
            continue;
        }
        let image = format!("sat-tel-{app}:demo");
        // Minikube forwards build options to its runtime's builder. In v1.39,
        // containerd/buildctl rejects Docker's --target and --build-arg flags.
        // Build with the host Docker CLI, then import into the selected profile;
        // --load ensures buildx also exports the result to the Docker daemon.
        let mut command = Command::new("docker");
        command.current_dir(root).args([
            "build",
            "--load",
            "--progress=plain",
            "--tag",
            &image,
            "--file",
            file,
        ]);
        if let Some(target) = target {
            command.args(["--target", target, "--build-arg", "VITE_FULL_STACK=1"]);
        }
        run(command.arg("."))?;
        mk(
            root,
            &["image", "load", "--daemon", "--overwrite=true", &image],
        )?;
        require_minikube_images(root, &[&image])?;
    }
    Ok(())
}

fn minikube_wait(root: &Path, app: &str) -> Result<()> {
    if let Err(error) = mk(
        root,
        &[
            "kubectl",
            "--",
            "-n",
            "sat-tel",
            "rollout",
            "status",
            &format!("deployment/sat-tel-{app}"),
            "--timeout=300s",
        ],
    ) {
        // Diagnostics must not turn the original rollout failure into success.
        let _ = mk(
            root,
            &[
                "kubectl", "--", "-n", "sat-tel", "get", "pods", "-o", "wide",
            ],
        );
        let _ = mk(
            root,
            &[
                "kubectl",
                "--",
                "-n",
                "sat-tel",
                "get",
                "events",
                "--sort-by=.lastTimestamp",
            ],
        );
        return Err(error);
    }
    Ok(())
}

fn cockpit_port() -> Result<u16> {
    let value = std::env::var("COCKPIT_PORT").unwrap_or_else(|_| "8080".into());
    value
        .parse::<u16>()
        .ok()
        .filter(|port| *port != 0)
        .ok_or_else(|| "COCKPIT_PORT must be a number from 1 to 65535".into())
}

fn minikube_open(root: &Path, port: u16) -> Result<()> {
    println!("Opening http://localhost:{port} — wait for 'Forwarding from' below.");
    println!(
        "Leave this terminal running. Ctrl+C closes the port-forward; Kubernetes stays running."
    );
    mk(
        root,
        &[
            "kubectl",
            "--",
            "-n",
            "sat-tel",
            "port-forward",
            "service/sat-tel-gateway",
            &format!("{port}:8080"),
            "--address=127.0.0.1",
        ],
    )
}

fn cockpit(root: &Path, args: &[String]) -> Result<()> {
    let all = match args {
        [] => false,
        [arg] if arg == "all" => true,
        _ => return Err("Usage: ./run.sh cockpit [all]".into()),
    };
    let port = cockpit_port()?;
    // Catch a forgotten foreground forward before spending time rebuilding.
    // Do not kill a process that happens to own this port.
    drop(TcpListener::bind(("127.0.0.1", port)).map_err(|error| {
        format!("Cannot open local port {port}: {error}. Stop the previous minikube-open/cockpit terminal with Ctrl+C, or choose another port with COCKPIT_PORT=8082 ./run.sh cockpit{}.", if all { " all" } else { "" })
    })?);

    let apps: &[&str] = if all {
        &["rust", "python", "recorder", "gateway"]
    } else {
        &["rust"]
    };
    let mut deployments: Vec<_> = apps
        .iter()
        .map(|app| format!("deployment/sat-tel-{app}"))
        .collect();
    if !all {
        deployments.push("deployment/sat-tel-gateway".into());
    }

    println!("[1/4] Checking the existing Minikube cockpit.");
    let mut check = mk_command(root);
    check
        .args(["kubectl", "--", "-n", "sat-tel", "get"])
        .args(&deployments)
        .args(["service/sat-tel-gateway", "-o", "name"]);
    run(&mut check).map_err(|error| format!("{error}. The selected Minikube profile must be running with Sat-Tel deployed; use ./run.sh minikube-up for first-time setup."))?;

    println!(
        "[2/4] Building and loading {}.",
        if all {
            "all five images"
        } else {
            "Rust and the shared cockpit frontend"
        }
    );
    let selected = if all { Vec::new() } else { vec!["rust".into()] };
    minikube_build(root, &selected)?;

    println!(
        "[3/4] Restarting {} and waiting for readiness. Restarted APIs clear runtime telemetry.",
        apps.join(", ")
    );
    // Do not call minikube-deploy here: reapplying the base manifests would
    // overwrite the user's current CPU allowances, environment and LAN setup.
    let mut restart = mk_command(root);
    restart
        .args(["kubectl", "--", "-n", "sat-tel", "rollout", "restart"])
        .args(apps.iter().map(|app| format!("deployment/sat-tel-{app}")));
    run(&mut restart)?;
    for app in apps {
        minikube_wait(root, app)?;
    }
    if !all {
        minikube_wait(root, "gateway")?;
    }

    println!("[4/4] Starting the cockpit port-forward.");
    minikube_open(root, port)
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
                || name.starts_with("cat_all")
                || [
                    "target",
                    "info",
                    "node_modules",
                    "dist",
                    "test-results",
                    "playwright-report",
                    "__pycache__",
                    "recordings",
                    "results",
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
                    "rs" | "py"
                        | "conf"
                        | "in"
                        | "txt"
                        | "toml"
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
                || name.ends_with(".Dockerfile")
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
        "Bonus services and comparison:\n\
        ./run.sh python-setup             create venv + install locked Python dependencies\n\
        ./run.sh python-run               FastAPI on :8081 (SATELLITE_FEED=demo for cockpit)\n\
        ./run.sh python-test              Python unit tests\n\
        ./run.sh bonus-check              Python lint + unit + shared contract checks\n\
        ./run.sh bonus-e2e                full-stack browser tests\n\
        ./run.sh record                   separate Rust recorder on :8090 (needs ffmpeg)\n\
        ./run.sh contract                 start isolated services, shared API + recording tests\n\
        ./run.sh bench [options]          legacy Python local comparison\n\
        ./run.sh telemetry-load [options] populate stores from LAN; keep rows for viewer testing\n\
        ./run.sh bench-lan [options]      native Rust LAN tester (--help for targets/options)\n\
        ./run.sh minikube-lan up --bind IP --client IP  expose existing API pods to tester\n\
        ./run.sh minikube-lan stats       Kubernetes API CPU/throttling table + CSV\n\
        ./run.sh minikube-lan down        remove LAN access; keep backend deployments\n\
        ./run.sh bench-check              native tester unit/integration checks\n\
        ./run.sh stack                    full Compose cockpit and recording services\n\
        ./run.sh cockpit [all]            rebuild, roll out, wait, then forward localhost:8080\n\
                                         default: Rust + shared UI; all: rebuild all services\n\
        ./run.sh minikube-up              start cluster, build images, deploy services\n\
        ./run.sh minikube-build [names]   Docker build + load (default all; e.g. rust recorder)\n\
        ./run.sh minikube-deploy          apply/restart services (clears runtime telemetry)\n\
        ./run.sh minikube-open            forward existing cockpit (no rebuild)\n\
        ./run.sh minikube-bench [1|4]     set optional API CPU budget, then benchmark\n\
        ./run.sh minikube-bench-logs       follow readable throughput results\n\
        ./run.sh minikube-bench-report     print comparison table and save HTML locally\n\
        ./run.sh minikube-status          show workloads and volumes\n\
        ./run.sh minikube-stop            stop cluster while retaining data\n"
    );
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
        Environment: API_URL, CONTAINER_ENGINE=docker|podman, SATELLITE_FEED, COCKPIT_PORT=8080"
    );
}

fn menu(root: &Path) -> Result<()> {
    loop {
        println!(
            "\n[o] Rebuild + open Kubernetes cockpit\n[d] Archive demo  [b] Build  [r] Run API  [l] Live satellites\n[w] Web dev  [c] Check  [t] Test  [e] Export source  [h] Help  [q] Quit"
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
            "o" => "cockpit",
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
    if ![
        "sample",
        "bench",
        "minikube-build",
        "minikube-bench",
        "bench-lan",
        "telemetry-load",
        "bench-host",
        "minikube-lan",
        "cockpit",
    ]
    .contains(&command)
        && args.len() > 1
    {
        return Err("Unexpected arguments; use ./run.sh help".into());
    }
    match command {
        "menu" => menu(root),
        "cockpit" => cockpit(root, &args[1..]),
        "help" | "--help" | "-h" => {
            help();
            Ok(())
        }
        "setup" => npm(root, &["ci"]),
        "python-setup" => {
            let executable =
                std::env::var("PYTHON_EXECUTABLE").unwrap_or_else(|_| "python3".into());
            run(Command::new(&executable).current_dir(root).args(["-c", "import sys; sys.exit(0 if sys.version_info >= (3,12) else 'Python 3.12+ required; set PYTHON_EXECUTABLE=python3.12')"]))?;
            run(Command::new(executable)
                .current_dir(root)
                .args(["-m", "venv", ".venv"]))?;
            python(
                root,
                &[
                    "-m",
                    "pip",
                    "install",
                    "-r",
                    "python_backend/requirements-dev.txt",
                ],
            )
        }
        "python-run" => python(root, &["-m", "sattel"]),
        "bonus-check" => {
            python(root, &["-m", "ruff", "check", "python_backend", "test_rig"])?;
            dispatch(root, &["python-test".into()])?;
            dispatch(root, &["contract".into()])
        }
        "bonus-e2e" => {
            dispatch(root, &["build".into()])?;
            npm(
                root,
                &[
                    "run",
                    "test:e2e",
                    "--",
                    "--config=playwright.bonus.config.ts",
                ],
            )
        }
        "python-test" => python(root, &["-m", "pytest", "python_backend/tests", "-q"]),
        "record" => cargo(root, &["run", "--locked", "--bin", "sat-tel-recorder"]),
        "contract" => {
            cargo(root, &["build", "--locked", "--bins"])?;
            python(root, &["test_rig/local.py"])
        }
        "telemetry-load" => run(Command::new("cargo")
            .current_dir(root)
            .args([
                "run",
                "--locked",
                "--release",
                "--manifest-path",
                "bench/Cargo.toml",
                "--bin",
                "telemetry-load",
                "--",
            ])
            .args(&args[1..])),
        "bench-lan" => {
            let mut command = Command::new("cargo");
            command
                .current_dir(root)
                .args([
                    "run",
                    "--locked",
                    "--release",
                    "--manifest-path",
                    "bench/Cargo.toml",
                    "--",
                ])
                .args(&args[1..]);
            run(&mut command)
        }
        "minikube-lan" => run(Command::new("python3")
            .current_dir(root)
            .arg("bench/kube_lan.py")
            .args(&args[1..])),
        "bench-host" => run(Command::new("python3")
            .current_dir(root)
            .arg("bench/host.py")
            .args(&args[1..])),
        "bench-check" => {
            cargo(
                root,
                &[
                    "fmt",
                    "--manifest-path",
                    "bench/Cargo.toml",
                    "--",
                    "--check",
                ],
            )?;
            cargo(
                root,
                &["test", "--locked", "--manifest-path", "bench/Cargo.toml"],
            )?;
            run(Command::new("python3").current_dir(root).args([
                "-m",
                "unittest",
                "discover",
                "-s",
                "bench",
                "-p",
                "test_*.py",
            ]))
        }
        "bench" => {
            cargo(root, &["build", "--locked", "--release", "--bins"])?;
            let mut parameters = vec!["test_rig/local.py", "--bench", "--release"];
            parameters.extend(args.iter().skip(1).map(String::as_str));
            python(root, &parameters)
        }
        "stack" => {
            let engine = std::env::var("CONTAINER_ENGINE").unwrap_or_else(|_| "docker".into());
            run(Command::new(engine)
                .current_dir(root)
                .args(["compose", "up", "--build"]))
        }
        "minikube-up" => {
            let driver = std::env::var("MINIKUBE_DRIVER").unwrap_or_else(|_| "docker".into());
            let cpus = std::env::var("MINIKUBE_CPUS").unwrap_or_else(|_| "4".into());
            let memory = std::env::var("MINIKUBE_MEMORY").unwrap_or_else(|_| "4096".into());
            mk(
                root,
                &[
                    "start", "--driver", &driver, "--cpus", &cpus, "--memory", &memory,
                ],
            )?;
            dispatch(root, &["minikube-build".into()])?;
            dispatch(root, &["minikube-deploy".into()])
        }
        "minikube-build" => minikube_build(root, &args[1..]),
        "minikube-deploy" => {
            require_minikube_images(
                root,
                &[
                    "sat-tel-rust:demo",
                    "sat-tel-python:demo",
                    "sat-tel-recorder:demo",
                    "sat-tel-gateway:demo",
                    "sat-tel-rig:demo",
                ],
            )?;
            mk(
                root,
                &["kubectl", "--", "apply", "-f", "deploy/k8s/stack.yaml"],
            )?;
            mk(
                root,
                &[
                    "kubectl",
                    "--",
                    "-n",
                    "sat-tel",
                    "rollout",
                    "restart",
                    "deployment",
                ],
            )?;
            for app in ["rust", "python", "recorder", "gateway"] {
                minikube_wait(root, app)?;
            }
            Ok(())
        }
        "minikube-open" => minikube_open(root, cockpit_port()?),
        "minikube-bench" => {
            if args.len() > 2
                || args
                    .get(1)
                    .is_some_and(|value| value != "1" && value != "4")
            {
                return Err("Usage: ./run.sh minikube-bench [1|4]".into());
            }
            let mut command = Command::new("python3");
            command
                .current_dir(root)
                .args(["test_rig/cluster.py", "run"]);
            if let Some(cpus) = args.get(1) {
                command.args(["--cpus", cpus]);
            }
            run(&mut command)
        }
        "minikube-bench-report" => run(Command::new("python3")
            .current_dir(root)
            .args(["test_rig/cluster.py", "report"])),
        "minikube-bench-logs" => mk(
            root,
            &[
                "kubectl",
                "--",
                "-n",
                "sat-tel",
                "logs",
                "-f",
                "job/sat-tel-throughput",
                "--pod-running-timeout=120s",
            ],
        ),
        "minikube-status" => mk(
            root,
            &[
                "kubectl",
                "--",
                "-n",
                "sat-tel",
                "get",
                "pods,services,pvc,jobs",
            ],
        ),
        "minikube-stop" => mk(root, &["stop"]),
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
