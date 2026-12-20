// Reads Wi-Fi credentials at build time from the environment or from the
// untracked cfg.toml, and hands them to the compiler as env vars. They are
// never printed and never appear in source.
use std::{env, fs};

fn toml_value(text: &str, key: &str) -> Option<String> {
    for line in text.lines() {
        let line = line.trim();
        if let Some((k, v)) = line.split_once('=') {
            if k.trim() == key {
                let v = v.trim();
                return v
                    .strip_prefix('"')
                    .and_then(|s| s.strip_suffix('"'))
                    .map(str::to_owned);
            }
        }
    }
    None
}

fn main() {
    embuild::espidf::sysenv::output();
    println!("cargo:rerun-if-changed=cfg.toml");
    println!("cargo:rerun-if-env-changed=SQUINT_WIFI_SSID");
    println!("cargo:rerun-if-env-changed=SQUINT_WIFI_PSK");
    let file = fs::read_to_string("cfg.toml").unwrap_or_default();
    let ssid = env::var("SQUINT_WIFI_SSID")
        .ok()
        .or_else(|| toml_value(&file, "wifi_ssid"))
        .filter(|s| !s.is_empty());
    let psk = env::var("SQUINT_WIFI_PSK")
        .ok()
        .or_else(|| toml_value(&file, "wifi_psk"))
        .unwrap_or_default();
    if let Some(ssid) = ssid {
        println!("cargo:rustc-env=SQUINT_WIFI_SSID={ssid}");
        println!("cargo:rustc-env=SQUINT_WIFI_PSK={psk}");
    }
}
