fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=assets/icon.ico");
        let ico_path = std::path::Path::new("assets/icon.ico");
        let ico_bytes = std::fs::read(ico_path).expect("read assets/icon.ico");
        let res_bytes = ico_to_win32_res(&ico_bytes);
        let out_dir = std::env::var_os("OUT_DIR").expect("OUT_DIR");
        let res_path = std::path::Path::new(&out_dir).join("blitz.res");
        std::fs::write(&res_path, res_bytes).expect("write blitz.res");
        println!("cargo:rustc-link-arg-bins={}", res_path.display());
    }
}

fn push_res_record(out: &mut Vec<u8>, res_type: u16, res_id: u16, mem_flags: u16, lang: u16, data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_le_bytes()); // DataSize
    out.extend_from_slice(&32u32.to_le_bytes()); // HeaderSize
    out.extend_from_slice(&0xFFFFu16.to_le_bytes()); // TYPE ordinal marker
    out.extend_from_slice(&res_type.to_le_bytes());
    out.extend_from_slice(&0xFFFFu16.to_le_bytes()); // NAME ordinal marker
    out.extend_from_slice(&res_id.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // DataVersion
    out.extend_from_slice(&mem_flags.to_le_bytes()); // MemoryFlags
    out.extend_from_slice(&lang.to_le_bytes()); // LanguageId
    out.extend_from_slice(&0u32.to_le_bytes()); // Version
    out.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    out.extend_from_slice(data);
    let pad = (4 - (data.len() % 4)) % 4;
    out.resize(out.len() + pad, 0);
}

fn ico_to_win32_res(ico: &[u8]) -> Vec<u8> {
    const RT_ICON: u16 = 3;
    const RT_GROUP_ICON: u16 = 14;
    const LANG_NEUTRAL: u16 = 0x0000;

    assert!(ico.len() >= 6, "invalid .ico header");
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    assert!(ico.len() >= 6 + count * 16, "truncated .ico directory");

    let mut res = Vec::with_capacity(ico.len() + 512);
    // Standard empty 32-byte .res file header record
    push_res_record(&mut res, 0, 0, 0, 0, &[]);

    let mut group = Vec::with_capacity(6 + count * 14);
    group.extend_from_slice(&ico[0..6]); // idReserved, idType, idCount

    for i in 0..count {
        let base = 6 + i * 16;
        let bytes_in_res = u32::from_le_bytes(ico[base + 8..base + 12].try_into().unwrap()) as usize;
        let image_offset = u32::from_le_bytes(ico[base + 12..base + 16].try_into().unwrap()) as usize;
        let img = &ico[image_offset..image_offset + bytes_in_res];
        let icon_id = (i + 1) as u16;

        push_res_record(&mut res, RT_ICON, icon_id, 0x1010, LANG_NEUTRAL, img);
        group.extend_from_slice(&ico[base..base + 12]);
        group.extend_from_slice(&icon_id.to_le_bytes());
    }

    push_res_record(&mut res, RT_GROUP_ICON, 1, 0x1030, LANG_NEUTRAL, &group);
    res
}
