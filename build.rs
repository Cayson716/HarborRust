//! Puts Harbor's manifest, icon and version details into the program. Without the manifest Windows refuses the see-through windows Harbor draws on the desktop.
fn main() {
    for f in ["src/app.manifest", "src/harbor.ico"] { println!("cargo:rerun-if-changed={f}"); } println!("cargo:rerun-if-env-changed=HARBOR_VERSION");
    let mut b: Vec<u8> = vec![]; let mut put = |kind: u16, id: u16, data: &[u8]| { b.extend((data.len() as u32).to_le_bytes()); b.extend(32u32.to_le_bytes()); for v in [0xFFFFu16, kind, 0xFFFF, id] { b.extend(v.to_le_bytes()); } b.extend(0u32.to_le_bytes()); b.extend([0x30, 0x10, 0x09, 0x04]); b.extend([0u8; 8]); b.extend(data); while b.len() % 4 != 0 { b.push(0); } };
    put(0, 0, &[]); put(24, 1, &std::fs::read("src/app.manifest").unwrap());
    // each picture on its own, then the list that ties them together
    let i = std::fs::read("src/harbor.ico").unwrap(); let n = u16::from_le_bytes([i[4], i[5]]); let mut group = i[..6].to_vec(); for k in 0..n { let e = &i[6 + k as usize * 16..][..16]; let at = |o: usize| u32::from_le_bytes(e[o..o + 4].try_into().unwrap()) as usize; put(3, k + 1, &i[at(12)..at(12) + at(8)]); group.extend(&e[..12]); group.extend((k + 1).to_le_bytes()); } put(14, 1, &group);
    let v = std::env::var("HARBOR_VERSION").unwrap_or_else(|_| std::env::var("CARGO_PKG_VERSION").unwrap()); put(16, 1, &version(&v));
    let f = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("harbor.res"); std::fs::write(&f, b).unwrap(); println!("cargo:rustc-link-arg-bins={}", f.display());
}
/// The "Details" page of the file's properties, and the name Task Manager shows.
fn version(v: &str) -> Vec<u8> {
    fn block(key: &str, text: bool, count: usize, value: &[u8], kids: &[Vec<u8>]) -> Vec<u8> { let mut b = vec![0, 0]; b.extend((count as u16).to_le_bytes()); b.extend((text as u16).to_le_bytes()); for c in key.encode_utf16().chain([0]) { b.extend(c.to_le_bytes()); } let pad = |b: &mut Vec<u8>| while b.len() % 4 != 0 { b.push(0); }; pad(&mut b); b.extend(value); for k in kids { pad(&mut b); b.extend(k); } let n = b.len() as u16; b[..2].copy_from_slice(&n.to_le_bytes()); b }
    let p: Vec<u32> = v.split('.').map(|x| x.parse().unwrap_or(0)).collect(); let (hi, lo) = (p[0] << 16 | p[1], p[2] << 16); let fixed: Vec<u8> = [0xFEEF04BD, 0x10000, hi, lo, hi, lo, 0x3F, 0, 0x40004, 1, 0, 0, 0u32].iter().flat_map(|x| x.to_le_bytes()).collect();
    let s = |k: &str, v: &str| { let w: Vec<u8> = v.encode_utf16().chain([0]).flat_map(|c| c.to_le_bytes()).collect(); block(k, true, w.len() / 2, &w, &[]) }; let table = block("040904B0", true, 0, &[], &[s("FileDescription", "Harbor"), s("ProductName", "Harbor"), s("FileVersion", v), s("ProductVersion", v), s("LegalCopyright", "MIT License")]);
    block("VS_VERSION_INFO", false, fixed.len(), &fixed, &[block("StringFileInfo", true, 0, &[], &[table]), block("VarFileInfo", true, 0, &[], &[block("Translation", false, 4, &[0x09, 0x04, 0xB0, 0x04], &[])])])
}
