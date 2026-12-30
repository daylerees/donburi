//! For tests/login: changes the login screen in the ways that Donburi's window does.
//! `login (window|password) (add|remove) <donburi>`. The password is read from the input.

use std::{io::Read, path::Path, process::ExitCode};

use donburi_core::{
    login::{self, Ask},
    store::Paths,
};

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let mut password = String::new();
    if args[0] == "password" {
        let _ = std::io::stdin().read_to_string(&mut password);
    }
    let ask = match args[0].as_str() {
        "window" => Ask::Window,
        _ => Ask::Password(password.trim_end()),
    };
    let paths = Paths::from_env().expect("has a home");
    let donburi = Path::new(&args[2]);
    let done = if args[1] == "add" {
        login::add(&paths, None, donburi, ask).map(|_| ())
    } else {
        login::remove(&paths, None, donburi, ask).map(|_| ())
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            println!("{}{e}", if e.password { "PASSWORD: " } else { "" });
            ExitCode::FAILURE
        }
    }
}
