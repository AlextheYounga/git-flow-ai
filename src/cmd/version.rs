use clap::Command;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const BUILD_DATE: &str = match option_env!("GIT_FLOW_BUILD_DATE") {
    Some(value) => value,
    None => "unknown",
};
const GIT_COMMIT: &str = match option_env!("GIT_FLOW_COMMIT") {
    Some(value) => value,
    None => "unknown",
};

pub fn command() -> Command {
    Command::new("version")
        .about("Show version information")
        .long_about("Display version information for git-flow-next.")
}

pub fn run() {
    print();
}

pub fn print() {
    println!("{VERSION} (git-flow-next)");
    if BUILD_DATE != "unknown" {
        println!("Build date: {BUILD_DATE}");
    }
    if GIT_COMMIT != "unknown" {
        println!("Git commit: {GIT_COMMIT}");
    }
}
