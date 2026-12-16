fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "Freefall for Fedora KDE Plasma 6 (Wayland)\n\
             Usage: freefall-kde [--fake]\n\n\
             Launches the native KDE tray icon, Control Center, Wayland layer-shell\n\
             Companion/Draw overlay, PipeWire capture & audio, EIS input, and auto-supervised brain."
        );
        return;
    }
    let fake = args.iter().any(|a| a == "--fake");
    if let Err(e) = freefall_linux::desktop_app::run_kde_app(fake) {
        eprintln!("freefall-kde: {e}");
        std::process::exit(1);
    }
}
