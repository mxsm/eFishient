//! Launch only the bundled eFishient receiver. The HTTP service outlives the
//! viewer so an unrelated Codex session keeps its outstanding tool/approval state.
use std::{
    env, io,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
};

fn receiver_script() -> io::Result<(PathBuf, PathBuf)> {
    let mut roots = vec![env::current_exe()?.with_file_name("receiver")];
    let project = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    if cfg!(debug_assertions) {
        let dist = project.join("dist");
        roots.push(dist.join("eFishient-Windows-x64/receiver"));
        roots.push(dist.join("eFishient-Classic-Windows-x64"));
        roots.push(dist.join("StackLamp-Windows-x64"));
    }
    for root in roots {
        if root.join("runtime/python.exe").is_file() {
            let source = project.join("python/efishient.py");
            if cfg!(debug_assertions) && source.is_file() {
                return Ok((root, source));
            }
            for name in ["efishient.py", "stacklamp.py"] {
                let script = root.join(name);
                if script.is_file() {
                    return Ok((root, script));
                }
            }
        }
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "未找到随包接收器，请完整解压便携 ZIP",
    ))
}

fn launch(observer: bool, port: u16) -> io::Result<Child> {
    let (root, script) = receiver_script()?;
    let exe = if observer {
        "runtime/python.exe"
    } else {
        "runtime/pythonw.exe"
    };
    let mut command = Command::new(root.join(exe));
    command
        .current_dir(&root)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .args(["-E", "-s", "-B", "-X", "utf8", "-u"])
        .stderr(Stdio::null());
    if script.parent() != Some(root.as_path()) {
        // An embedded interpreter's ._pth can pin imports to its old portable
        // folder. Run the checkout and import its sibling modules together.
        command.args(["-c", "import os, runpy, sys; p = sys.argv.pop(1); sys.path.insert(0, os.path.dirname(p)); runpy.run_path(p, run_name='__main__')"]);
    }
    command.arg(script);
    if observer {
        command
            .arg("observe-tools")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
    } else {
        command
            .args(["serve", "--source", "codex", "--follow-codex", "--port"])
            .arg(port.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::null());
    }
    command.spawn()
}

pub fn start_observer() -> io::Result<Child> {
    launch(true, 0)
}
pub fn start_receiver(port: u16) -> io::Result<Child> {
    launch(false, port)
}
