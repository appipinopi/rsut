mod args;
#[cfg(feature = "gui")]
mod gui;

fn main() {
    #[cfg(feature = "gui")]
    {
        let argv: Vec<String> = std::env::args().collect();
        let wants_gui = argv.len() == 1 || argv.get(1).map(|arg| arg == "gui").unwrap_or(false);
        if wants_gui {
            gui::run();
            return;
        }
    }
    args::run();
}
