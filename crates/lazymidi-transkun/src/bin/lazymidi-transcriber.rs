fn main() {
    let mut args = std::env::args_os().skip(1);
    let probe = match args.next().as_deref().and_then(|s| s.to_str()) {
        Some("--transkun-probe") => true,
        Some("--transkun-worker") => false,
        _ => std::process::exit(2),
    };
    std::process::exit(lazymidi_transkun::worker::child(args.collect(), probe));
}
