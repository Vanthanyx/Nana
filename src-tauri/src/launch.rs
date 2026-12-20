use crate::manifest::is_safe_path;
use std::path::Path;
use std::process::Command;

pub fn run(dir: &Path, exe: &str) -> Result<(), String> {
    if !is_safe_path(exe) {
        return Err("The install looks broken. Try Repair.".into());
    }
    let path = dir.join(exe);
    if !path.is_file() {
        return Err("The game file is missing. Try Repair.".into());
    }
    Command::new(&path)
        .current_dir(dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Couldn't start BananaSandwich: {e}"))
}
