use std::process::Command;

pub fn run(cmd: &str) {
    match Command::new("sh").arg("-c").arg(cmd).status() {
        Ok(status) => {
            if !status.success() {
                let code = status.code().unwrap_or(-1);
                eprintln!("[warn] command exited with {code}: {cmd}");
            }
        }
        Err(e) => {
            eprintln!("[error] failed to exec `{cmd}`: {e}");
        }
    }
}
