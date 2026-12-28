fn main() {
    println!("cargo:rerun-if-changed=src/game_gain.cpp");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        cc::Build::new().cpp(true).file("src/game_gain.cpp")
            .flag("/std:c++17").flag("/EHsc").compile("vm_game_gain");
    }
}
