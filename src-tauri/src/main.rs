#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // `OrjusHub.exe task ...` works on the board without opening a window
    if args.first().is_some_and(|a| a == "task") {
        match orjus_hub::task_cli(&args[1..]) {
            Ok(text) => println!("{text}"),
            Err(error) => {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        return;
    }
    orjus_hub::run()
}
