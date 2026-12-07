#![cfg(unix)]

use std::{
    fs,
    net::TcpListener,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Command, Output},
    time::{SystemTime, UNIX_EPOCH},
};

// Exercise the real CLI without requiring Docker or changing a real cluster.
// Each test gets separate fake executables, image state and a command journal.
struct Rig {
    dir: PathBuf,
    port: u16,
}

impl Rig {
    fn new() -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "sat-tel-minikube-cli-{}-{stamp}",
            std::process::id()
        ));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("images"), "").unwrap();
        for (name, script) in [
            (
                "docker",
                r#"#!/bin/sh
set -eu
printf 'docker %s\n' "$*" >> "$SAT_TEL_TEST_LOG"
if [ "${SAT_TEL_TEST_FAIL:-}" = build ]; then exit 42; fi
"#,
            ),
            (
                "minikube",
                r#"#!/bin/sh
set -eu
printf 'minikube %s\n' "$*" >> "$SAT_TEL_TEST_LOG"
[ "$1" = -p ] && [ "$2" = sat-tel-test ] || exit 90
shift 2
case "$1 ${2:-}" in
  'image load')
    if [ "${SAT_TEL_TEST_FAIL:-}" = load ]; then exit 43; fi
    if [ "${SAT_TEL_TEST_FAIL:-}" != missing ]; then
      for image do :; done
      printf 'docker.io/library/%s\n' "$image" >> "$SAT_TEL_TEST_IMAGES"
    fi
    ;;
  'image ls')
    if [ "${SAT_TEL_TEST_FAIL:-}" = list ]; then exit 44; fi
    cat "$SAT_TEL_TEST_IMAGES"
    ;;
  'image build') exit 91 ;;
esac
case "$*" in
  *'get deployment/'*)
    if [ "${SAT_TEL_TEST_FAIL:-}" = preflight ]; then exit 46; fi
    ;;
  *'rollout restart'*)
    if [ "${SAT_TEL_TEST_FAIL:-}" = restart ]; then exit 47; fi
    ;;
  *'rollout status'*)
    if [ "${SAT_TEL_TEST_FAIL:-}" = rollout ]; then exit 45; fi
    if [ "${SAT_TEL_TEST_FAIL:-}" = gateway ]; then
      case "$*" in *'deployment/sat-tel-gateway'*) exit 48 ;; esac
    fi
    ;;
  *'port-forward'*)
    if [ "${SAT_TEL_TEST_FAIL:-}" = forward ]; then exit 49; fi
    ;;
esac
"#,
            ),
        ] {
            let path = dir.join(name);
            fs::write(&path, script).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let socket = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = socket.local_addr().unwrap().port();
        Self { dir, port }
    }

    fn run(&self, args: &[&str], failure: &str) -> Output {
        self.run_on_port(args, failure, &self.port.to_string())
    }

    fn run_on_port(&self, args: &[&str], failure: &str, port: &str) -> Output {
        let mut paths = vec![self.dir.clone()];
        paths.extend(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        ));
        Command::new(env!("CARGO_BIN_EXE_satellite-tool"))
            .args(args)
            .env("PATH", std::env::join_paths(paths).unwrap())
            .env("MINIKUBE_PROFILE", "sat-tel-test")
            .env("COCKPIT_PORT", port)
            .env("SAT_TEL_TEST_LOG", self.dir.join("commands"))
            .env("SAT_TEL_TEST_IMAGES", self.dir.join("images"))
            .env("SAT_TEL_TEST_FAIL", failure)
            .output()
            .unwrap()
    }

    fn log(&self) -> String {
        fs::read_to_string(self.dir.join("commands")).unwrap_or_default()
    }

    fn seed_images(&self) {
        let images = ["rust", "recorder", "python", "gateway", "rig"]
            .map(|name| format!("docker.io/library/sat-tel-{name}:demo\n"))
            .concat();
        fs::write(self.dir.join("images"), images).unwrap();
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn recovery_builds_only_selected_images_and_imports_them_into_selected_profile() {
    let rig = Rig::new();
    let output = rig.run(&["minikube-build", "rust", "recorder"], "");
    assert!(output.status.success(), "{output:?}");
    let log = rig.log();
    assert_eq!(log.matches("docker build ").count(), 2);
    assert_eq!(
        log.matches("image load --daemon --overwrite=true").count(),
        2
    );
    assert!(log.contains("--load --progress=plain"));
    assert!(log.contains("--target telemetry --build-arg VITE_FULL_STACK=1"));
    assert!(log.contains("--target recorder --build-arg VITE_FULL_STACK=1"));
    assert!(!log.contains("sat-tel-python"));
    assert!(!log.contains("image build"));
    assert!(!log.contains("kubectl"));
}

#[test]
fn complete_up_builds_all_five_images_before_applying_manifests() {
    let rig = Rig::new();
    let output = rig.run(&["minikube-up"], "");
    assert!(output.status.success(), "{output:?}");
    let log = rig.log();
    assert_eq!(log.matches("docker build ").count(), 5);
    assert_eq!(log.matches("image load ").count(), 5);
    assert!(log.contains("--file python_backend/Dockerfile"));
    assert!(log.contains("--file deploy/gateway.Dockerfile"));
    assert!(log.contains("--file test_rig/Dockerfile"));
    assert!(log.rfind("image load ").unwrap() < log.find("kubectl -- apply").unwrap());
    assert_eq!(log.matches("rollout status ").count(), 4);
}

#[test]
fn build_failure_stops_up_before_loading_or_deploying_even_with_old_images() {
    let rig = Rig::new();
    rig.seed_images();
    let output = rig.run(&["minikube-up"], "build");
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("42"));
    let log = rig.log();
    assert_eq!(log.matches("docker build ").count(), 1);
    assert!(!log.contains("image load"));
    assert!(!log.contains("kubectl"));
}

#[test]
fn load_or_verification_failure_stops_before_the_next_build_or_deploy() {
    for failure in ["load", "missing", "list"] {
        let rig = Rig::new();
        let output = rig.run(&["minikube-up"], failure);
        assert!(!output.status.success(), "{failure}: {output:?}");
        let log = rig.log();
        assert_eq!(log.matches("docker build ").count(), 1, "{failure}");
        assert!(!log.contains("kubectl"), "{failure}");
        if failure == "missing" {
            assert!(String::from_utf8_lossy(&output.stderr).contains("Missing Minikube images"));
        }
    }
}

#[test]
fn deploy_with_missing_images_does_not_restart_existing_services() {
    let rig = Rig::new();
    let output = rig.run(&["minikube-deploy"], "");
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("sat-tel-rust:demo"));
    assert!(!rig.log().contains("kubectl"));
}

#[test]
fn invalid_selection_stops_before_any_build() {
    let rig = Rig::new();
    let output = rig.run(&["minikube-build", "rust", "unknown"], "");
    assert!(!output.status.success());
    assert!(rig.log().is_empty());
}

#[test]
fn rollout_failure_prints_diagnostics_and_stays_failed() {
    let rig = Rig::new();
    rig.seed_images();
    let output = rig.run(&["minikube-deploy"], "rollout");
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("45"));
    let log = rig.log();
    assert!(log.contains("get pods -o wide"));
    assert!(log.contains("get events --sort-by=.lastTimestamp"));
    assert_eq!(log.matches("rollout status ").count(), 1);
}

#[test]
fn cockpit_builds_loads_restarts_waits_and_forwards_in_order() {
    let rig = Rig::new();
    let output = rig.run(&["cockpit"], "");
    assert!(output.status.success(), "{output:?}");
    let log = rig.log();
    let steps = [
        "get deployment/sat-tel-rust deployment/sat-tel-gateway service/sat-tel-gateway -o name",
        "docker build ",
        "image load --daemon --overwrite=true sat-tel-rust:demo",
        "image ls --format=short",
        "rollout restart deployment/sat-tel-rust\n",
        "rollout status deployment/sat-tel-rust --timeout=300s",
        "rollout status deployment/sat-tel-gateway --timeout=300s",
        "port-forward service/sat-tel-gateway",
    ];
    let positions: Vec<_> = steps
        .iter()
        .map(|step| {
            log.find(step)
                .unwrap_or_else(|| panic!("Missing {step}: {log}"))
        })
        .collect();
    assert!(positions.windows(2).all(|pair| pair[0] < pair[1]), "{log}");
    assert_eq!(log.matches("docker build ").count(), 1);
    assert_eq!(log.matches("rollout restart ").count(), 1);
    assert_eq!(log.matches("rollout status ").count(), 2);
    assert!(!log.contains("sat-tel-python"));
    assert!(!log.contains("sat-tel-recorder"));
    assert!(!log.contains("apply "));
    assert!(!log.contains("patch "));
    assert!(!log.contains("set resources"));
    assert!(!log.contains(" stop"));
    assert!(log.contains(&format!("{}:8080 --address=127.0.0.1", rig.port)));
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains(&format!("http://localhost:{}", rig.port)));
    assert!(text.contains("Leave this terminal running"));
}

#[test]
fn cockpit_all_builds_all_images_before_restarting_the_four_services() {
    let rig = Rig::new();
    let output = rig.run(&["cockpit", "all"], "");
    assert!(output.status.success(), "{output:?}");
    let log = rig.log();
    assert_eq!(log.matches("docker build ").count(), 5);
    assert_eq!(log.matches("image load ").count(), 5);
    assert!(log.rfind("image load ").unwrap() < log.find("rollout restart ").unwrap());
    assert!(log.contains("rollout restart deployment/sat-tel-rust deployment/sat-tel-python deployment/sat-tel-recorder deployment/sat-tel-gateway"));
    assert_eq!(log.matches("rollout status ").count(), 4);
    assert!(log.rfind("rollout status ").unwrap() < log.find("port-forward ").unwrap());
    assert!(!log.contains("apply "));
    assert!(!log.contains("patch "));
}

#[test]
fn cockpit_stops_after_build_import_or_image_verification_failure() {
    for failure in ["build", "load", "missing", "list"] {
        let rig = Rig::new();
        let output = rig.run(&["cockpit"], failure);
        assert!(!output.status.success(), "{failure}: {output:?}");
        let log = rig.log();
        assert_eq!(log.matches("docker build ").count(), 1, "{failure}");
        assert!(!log.contains("rollout restart"), "{failure}");
        assert!(!log.contains("port-forward"), "{failure}");
        if failure == "build" {
            assert!(!log.contains("image load"));
        }
    }
}

#[test]
fn cockpit_stops_after_missing_stack_or_restart_failure() {
    for (failure, code) in [("preflight", "46"), ("restart", "47")] {
        let rig = Rig::new();
        let output = rig.run(&["cockpit"], failure);
        assert!(!output.status.success(), "{failure}: {output:?}");
        assert!(String::from_utf8_lossy(&output.stderr).contains(code));
        let log = rig.log();
        assert!(!log.contains("rollout status"));
        assert!(!log.contains("port-forward"));
        if failure == "preflight" {
            assert!(!log.contains("docker build"));
        }
    }
}

#[test]
fn cockpit_readiness_failure_prints_diagnostics_without_opening() {
    for failure in ["rollout", "gateway"] {
        let rig = Rig::new();
        let output = rig.run(&["cockpit"], failure);
        assert!(!output.status.success(), "{failure}: {output:?}");
        let log = rig.log();
        assert!(log.contains("get pods -o wide"));
        assert!(log.contains("get events --sort-by=.lastTimestamp"));
        assert!(!log.contains("port-forward"));
    }
}

#[test]
fn cockpit_port_forward_failure_remains_a_failure() {
    let rig = Rig::new();
    let output = rig.run(&["cockpit"], "forward");
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("49"));
    assert!(rig.log().contains("port-forward service/sat-tel-gateway"));
}

#[test]
fn cockpit_rejects_bad_arguments_and_ports_before_running_commands() {
    for args in [
        &["cockpit", "unknown"][..],
        &["cockpit", "all", "extra"][..],
    ] {
        let rig = Rig::new();
        assert!(!rig.run(args, "").status.success());
        assert!(rig.log().is_empty());
    }
    for port in ["0", "65536", "abc"] {
        let rig = Rig::new();
        let output = rig.run_on_port(&["cockpit"], "", port);
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("COCKPIT_PORT"));
        assert!(rig.log().is_empty());
    }
}

#[test]
fn cockpit_catches_occupied_port_before_rebuilding_and_does_not_kill_listener() {
    let rig = Rig::new();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let output = rig.run_on_port(&["cockpit"], "", &address.port().to_string());
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("Stop the previous minikube-open/cockpit terminal with Ctrl+C"));
    assert!(rig.log().is_empty());
    assert!(std::net::TcpStream::connect(address).is_ok());
}

#[test]
fn minikube_open_remains_a_forward_only_command() {
    let rig = Rig::new();
    let output = rig.run(&["minikube-open"], "");
    assert!(output.status.success(), "{output:?}");
    assert_eq!(rig.log().lines().count(), 1);
    assert!(rig.log().contains("port-forward service/sat-tel-gateway"));
}
