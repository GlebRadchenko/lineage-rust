use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok().filter(|o| o.status.success())?;
    let text = String::from_utf8(output.stdout).ok()?;
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    for path in ["HEAD"].into_iter().chain(git(&["symbolic-ref", "-q", "HEAD"]).as_deref()) {
        if let Some(file) = git(&["rev-parse", "--git-path", path]) {
            println!("cargo:rerun-if-changed={file}");
        }
    }
    let hash = git(&["rev-parse", "--short", "HEAD"]).unwrap_or_default();
    println!("cargo:rustc-env=KILLER_GIT_HASH={hash}");
    // Startup (building the app, loading the first tile) overflowed the 1 MB main thread stack of a Windows
    // release build; the other desktop platforms give it 8 MB.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
        println!("cargo:rustc-link-arg-bins={}", if msvc { "/STACK:8388608" } else { "-Wl,--stack,8388608" });
        // The executable is windowed and opens no console (a portable install logs to `killer.log` beside it).
        // `KILLER_WINDOWS_GUI=0` builds a console executable instead, for development with stderr logs.
        println!("cargo:rerun-if-env-changed=KILLER_WINDOWS_GUI");
        // The executable's icon (resource id 1), also used for the window by `app.rs`.
        println!("cargo:rerun-if-changed=assets/arena.rc");
        println!("cargo:rerun-if-changed=assets/arena.ico");
        #[cfg(windows)]
        if let Err(error) = embed_resource::compile("assets/arena.rc", embed_resource::NONE).manifest_optional() {
            println!("cargo:warning=icon not embedded: {error}");
        }
        if std::env::var_os("KILLER_WINDOWS_GUI").is_none_or(|value| value != "0") {
            if msvc {
                println!("cargo:rustc-link-arg-bins=/SUBSYSTEM:WINDOWS");
                println!("cargo:rustc-link-arg-bins=/ENTRY:mainCRTStartup");
            } else {
                println!("cargo:rustc-link-arg-bins=-Wl,--subsystem,windows");
            }
        }
    }
}
