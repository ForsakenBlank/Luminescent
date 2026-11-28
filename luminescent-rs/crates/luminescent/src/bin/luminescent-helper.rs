//! `luminescent-helper`: run by pkexec for the changes that need root. It makes only what is on the allow-list
//! in `lum_helper` and says what went wrong on stderr (the app shows the last line).

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let writes = match lum_helper::parse(&args) {
        Ok(writes) => writes,
        Err(e) => {
            eprintln!("refused: {e}");
            return ExitCode::from(2);
        }
    };
    run(&writes)
}

#[cfg(target_os = "linux")]
fn run(writes: &[lum_helper::Write]) -> ExitCode {
    for w in writes {
        if let Err(e) = lum_helper::apply(w) {
            eprintln!("{e}");
            return ExitCode::from(1);
        }
    }
    ExitCode::SUCCESS
}

#[cfg(not(target_os = "linux"))]
fn run(_writes: &[lum_helper::Write]) -> ExitCode {
    eprintln!("only on Linux");
    ExitCode::from(1)
}
