use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};
const BIN: &str = env!("CARGO_BIN_EXE_tramavelo");
const FIX: &str = "tests/fixtures/triangle.glb";
fn run(a: &[&str]) -> Output {
    Command::new(BIN).args(a).output().unwrap()
}
struct Temp(PathBuf);
impl Temp {
    fn new(name: &str) -> Self {
        let p = std::env::temp_dir().join(format!("tramavelo-test-{}-{name}", std::process::id()));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn inspect_and_validate_fixture() {
    let x = run(&["inspect", FIX, "--format", "json"]);
    assert!(x.status.success(), "{}", String::from_utf8_lossy(&x.stderr));
    let d: serde_json::Value = serde_json::from_slice(&x.stdout).unwrap();
    assert_eq!(d["triangles"], 1);
    assert_eq!(d["cameras"][0]["name"], "TestCamera");
    assert!(run(&["validate", FIX]).status.success());
    assert!(!run(&["validate", FIX, "--camera", "missing"])
        .status
        .success());
    assert!(!run(&["inspect", FIX, "--overwite"]).status.success());
    assert!(!run(&["inspect", FIX, "--output", "x"]).status.success());
}
#[test]
fn render_refuses_overwrite_and_rejects_bad_time() {
    let t = Temp::new("out");
    let file = t.0.join("frame.png");
    let file_s = file.to_str().unwrap();
    let a = [
        "render",
        FIX,
        "--size",
        "128x128",
        "--frame",
        "0",
        "--output",
        file_s,
        "--threads",
        "1",
    ];
    let x = run(&a);
    assert!(
        x.status.success(),
        "{:?}",
        String::from_utf8_lossy(&x.stderr)
    );
    let first = fs::read(&file).unwrap();
    assert!(first.starts_with(b"\x89PNG"));
    assert!(!run(&a).status.success());
    assert_eq!(first, fs::read(&file).unwrap());
    let wrong = t.0.join("wrong.png");
    assert!(!run(&[
        "render",
        FIX,
        "--size",
        "128x128",
        "--frame",
        "25",
        "--output",
        wrong.to_str().unwrap()
    ])
    .status
    .success());
    assert!(!wrong.exists());
}
#[test]
fn input_validation_rejects_truncated_glb() {
    let t = Temp::new("input");
    let p = t.0.join("bad.glb");
    let b = fs::read(Path::new(FIX)).unwrap();
    fs::write(&p, &b[..b.len() - 16]).unwrap();
    assert!(!run(&["validate", p.to_str().unwrap()]).status.success());
}
