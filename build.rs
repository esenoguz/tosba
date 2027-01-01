// Wrap the multi-resolution ICO as RT_ICON and RT_GROUP_ICON resources.
use std::{env, fs, path::PathBuf};
fn resource(out: &mut Vec<u8>, kind: u16, id: u16, bytes: &[u8]) {
    out.extend((bytes.len() as u32).to_le_bytes());
    for word in [32, 0, 0xffff, kind, 0xffff, id, 0, 0, 0, 0, 0, 0, 0, 0] {
        out.extend(word.to_le_bytes());
    }
    out.extend(bytes);
    while out.len() % 4 != 0 {
        out.push(0);
    }
}
fn main() {
    println!("cargo:rerun-if-changed=src/tosba.ico");
    if env::var("CARGO_CFG_TARGET_OS").unwrap() != "windows" {
        return;
    }
    let ico = fs::read("src/tosba.ico").unwrap();
    let mut group = ico[..6].to_vec();
    let mut out = Vec::new();
    resource(&mut out, 0, 0, &[]);
    for id in 1..=u16::from_le_bytes([ico[4], ico[5]]) {
        let p = 6 + (id as usize - 1) * 16;
        let read = |i: usize| u32::from_le_bytes(ico[i..i + 4].try_into().unwrap()) as usize;
        let offset = read(p + 12);
        resource(&mut out, 3, id, &ico[offset..offset + read(p + 8)]);
        group.extend(&ico[p..p + 12]);
        group.extend(id.to_le_bytes());
    }
    resource(&mut out, 14, 1, &group);
    let file = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("tosba.res");
    fs::write(&file, out).unwrap();
    println!("cargo:rustc-link-arg-bin=tosba={}", file.display());
}
