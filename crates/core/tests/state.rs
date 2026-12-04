use sidecar_core::{Manifest, State};
use std::path::PathBuf;

#[test]
fn duplicates() {
    let state = seed(
        r#"
        [project]
        name = "app"

        [[sidecars]]
        name = "api"
        command = "cargo"

        [[sidecars]]
        name = "api"
        command = "cargo"
        "#,
    );

    let diagnostics = state.diagnostics();
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic.message.contains("duplicate sidecar name"))
    );
}

#[test]
fn optional() {
    let state = seed(
        r#"
        [project]
        name = "app"

        [[sidecars]]
        name = "api"
        command = "cargo"
        "#,
    );
    let diagnostics = state.diagnostics();
    assert!(
        !diagnostics
            .iter()
            .any(|diagnostic| diagnostic.path == "sidecars[0].inspect_socket")
    );
}

#[test]
fn solo() {
    let state = seed(
        r#"
        [project]
        name = "cells"

        [[sidecars]]
        name = "server"
        command = "cargo"
        args = ["run", "--quiet", "-p", "server-cell", "--"]
        "#,
    );

    let diagnostics = state.diagnostics();
    assert!(
        !diagnostics
            .iter()
            .any(|diagnostic| diagnostic.path == "app")
    );
}

#[test]
fn empty() {
    let state = seed(
        r#"
        [project]
        name = "empty"
        "#,
    );

    let diagnostics = state.diagnostics();
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic.path == "app" && diagnostic.message.contains("no app or sidecar command")
    }));
}

#[test]
fn untouched() {
    let state = seed(
        r#"
        [project]
        name = "cells"

        [[sidecars]]
        name = "server"
        command = "cargo"
        args = ["run", "--quiet", "-p", "server-cell"]
        "#,
    );

    assert!(state.diagnostics().is_empty());
    let plan = state.plan().expect("plan");
    assert_eq!(
        plan.targets[0].parameters,
        vec!["run", "--quiet", "-p", "server-cell"]
    );
}

#[test]
fn separated() {
    let state = seed(
        r#"
        [project]
        name = "cells"

        [[sidecars]]
        name = "server"
        command = "cargo"
        args = ["run", "--quiet", "-p", "server-cell", "--"]
        "#,
    );

    let diagnostics = state.diagnostics();
    assert!(
        !diagnostics
            .iter()
            .any(|diagnostic| diagnostic.message.contains("--sidecar-stamp"))
    );
}

#[test]
fn legacy() {
    let err = toml::from_str::<Manifest>(
        r#"
        [project]
        name = "legacy"

        [[sidecars]]
        name = "server"
        command = "cargo"
        stamp_via_env = true
        endpoint_env = "SIDECAR_RUNTIME_ENDPOINT"
        "#,
    )
    .unwrap_err()
    .to_string();

    assert!(err.contains("unknown field"));
}

#[test]
fn planned() {
    let state = seed(
        r#"
        [project]
        name = "app"

        [app]
        name = "desktop"
        command = "pnpm"
        args = ["tauri", "dev"]
        "#,
    );

    let plan = state.plan().expect("plan");
    assert_eq!(plan.project, "app");
    assert_eq!(plan.namespace, "default");
    assert_eq!(plan.app.unwrap().command, "pnpm");
    assert_eq!(plan.targets.len(), 1);
}

#[test]
fn marked() {
    let state = seed(
        r#"
        [project]
        name = "app"

        [[sidecars]]
        name = "api"
        command = "cargo"
        "#,
    );

    let plan = state.plan().expect("plan");
    let target = &plan.targets[0];
    assert!(
        !target
            .parameters
            .iter()
            .any(|arg| arg.starts_with("--sidecar-stamp=")),
        "the target's own arguments carry no stamp"
    );
    let stamp = target.stamp.arguments().join(" ");
    assert!(stamp.starts_with("--sidecar-stamp=v=1;"));
    assert!(!stamp.contains(";e="));
}

#[test]
fn leased() {
    let state = seed(
        r#"
        [project]
        name = "site"

        [app]
        name = "web"
        command = "pnpm"
        port = 0
        health_url = "http://127.0.0.1:{port}"
        "#,
    );

    let plan = state.plan().expect("plan");
    let app = plan.app.expect("app should plan");
    assert_eq!(app.port, Some(0));
    assert_eq!(app.health.as_deref(), Some("http://127.0.0.1:{port}"));
    let target = plan.targets.first().expect("target should exist");
    assert_eq!(target.port, Some(0));
}

#[test]
fn pinned() {
    let state = seed(
        r#"
        [project]
        name = "site"

        [[sidecars]]
        name = "api"
        command = "cargo"
        port = 3901
        "#,
    );

    let plan = state.plan().expect("plan");
    let target = plan.targets.first().expect("target should exist");
    assert_eq!(target.port, Some(3901));
    assert_eq!(target.health, None);
}

fn seed(text: &str) -> State {
    State {
        path: PathBuf::from("inline.toml"),
        config: toml::from_str(text).unwrap(),
    }
}

#[test]
fn declared() {
    let state = seed(
        r#"
        [project]
        name = "site"
        namespace = "lab"

        [[sidecars]]
        name = "api"
        command = "cargo"
        inspect = {}
        "#,
    );

    let plan = state.plan().expect("plan");
    let target = plan.targets.first().expect("target should exist");
    assert!(
        target.inspect,
        "the declared section should plan as inspect"
    );
}

#[test]
fn refused() {
    let text = r#"
        [project]
        name = "site"

        [[sidecars]]
        name = "api"
        command = "cargo"
        inspect = { url = "unix:///tmp/api.sock" }
        "#;

    let parsed: Result<sidecar_core::Manifest, _> = toml::from_str(text);
    assert!(parsed.is_err(), "a transport field must not be accepted");
}
