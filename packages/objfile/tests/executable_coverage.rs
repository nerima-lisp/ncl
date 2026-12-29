//! Executable envelope validation coverage.
#![expect(
    clippy::expect_used,
    clippy::redundant_clone,
    reason = "The object fixture is cloned for an independent mutation, while expect reports invalid fixture setup at the assertion site."
)]

use ncl_objfile::*;

fn image(architecture: Architecture) -> ExecutableImage {
    ExecutableImage {
        architecture,
        code: vec![0xc3, 0x90],
        metadata: vec![1, 2],
    }
}

#[test]
fn mach_data_segment_contains_large_metadata() {
    for size in [4096, 4097, 8192, 8193] {
        let mut input = image(Architecture::X86_64);
        input.metadata = vec![0; size];
        let bytes =
            write_mach_executable(&input, MachArchitecture::X86_64).expect("Mach executable");
        let data = 32 + 152;
        let vmsize = u64::from_le_bytes(bytes[data + 32..data + 40].try_into().expect("vmsize"));
        let filesize =
            u64::from_le_bytes(bytes[data + 48..data + 56].try_into().expect("filesize"));
        assert_eq!(filesize, size as u64);
        assert!(vmsize >= filesize, "metadata length {size}");
        assert_eq!(vmsize % 4096, 0);
    }
}

#[test]
fn elf_executable_rejects_header_and_segment_metadata_errors() {
    let valid = write_elf_executable(&image(Architecture::X86_64)).expect("valid executable");
    let mut bad = valid.clone();
    bad[0] = 0;
    assert_eq!(
        validate_elf_executable(&bad, Architecture::X86_64),
        Err(ObjectError::InvalidStructure(
            "not a little-endian ELF64 executable",
        ))
    );

    let mut bad = valid.clone();
    bad[4] = 1;
    assert_eq!(
        validate_elf_executable(&bad, Architecture::X86_64),
        Err(ObjectError::InvalidStructure(
            "not a little-endian ELF64 executable",
        ))
    );
    let mut bad = valid.clone();
    bad[16..18].copy_from_slice(&1u16.to_le_bytes());
    assert_eq!(
        validate_elf_executable(&bad, Architecture::X86_64),
        Err(ObjectError::InvalidStructure("not an ELF executable"))
    );
    let mut bad = valid.clone();
    bad[18..20].copy_from_slice(&183u16.to_le_bytes());
    assert_eq!(
        validate_elf_executable(&bad, Architecture::X86_64),
        Err(ObjectError::InvalidField {
            field: "ELF machine",
            value: 183,
        })
    );

    let mut bad = valid.clone();
    bad[64..68].copy_from_slice(&0u32.to_le_bytes());
    assert_eq!(
        validate_elf_executable(&bad, Architecture::X86_64),
        Err(ObjectError::InvalidStructure(
            "missing NCL executable segments"
        ))
    );
    let mut bad = valid.clone();
    bad[68..72].copy_from_slice(&4u32.to_le_bytes());
    assert_eq!(
        validate_elf_executable(&bad, Architecture::X86_64),
        Err(ObjectError::InvalidStructure(
            "missing NCL executable segments"
        ))
    );
    let mut bad = valid.clone();
    bad[64 + 32..64 + 40].copy_from_slice(&u64::MAX.to_le_bytes());
    assert!(matches!(
        validate_elf_executable(&bad, Architecture::X86_64),
        Err(ObjectError::OutOfBounds {
            section: "ELF load segment",
            ..
        })
    ));
}

#[test]
fn elf_executable_checks_entry_and_architecture_variants() {
    let arm = image(Architecture::Aarch64);
    let bytes = write_elf_executable(&arm).expect("AArch64 executable");
    assert_eq!(
        validate_elf_executable(&bytes, Architecture::Aarch64),
        Ok(())
    );
    let mut bad_entry = bytes;
    bad_entry[24..32].copy_from_slice(&u64::MAX.to_le_bytes());
    assert_eq!(
        validate_elf_executable(&bad_entry, Architecture::Aarch64),
        Err(ObjectError::InvalidStructure(
            "ELF entry is outside executable segment",
        ))
    );
}

#[test]
fn elf_executable_requires_rx_text_and_rw_metadata_segments() {
    let valid = write_elf_executable(&image(Architecture::X86_64)).expect("valid executable");

    let mut non_load = valid.clone();
    non_load[64..68].copy_from_slice(&2u32.to_le_bytes());
    assert_eq!(
        validate_elf_executable(&non_load, Architecture::X86_64),
        Err(ObjectError::InvalidStructure(
            "missing NCL executable segments"
        ))
    );

    let mut non_executable_text = valid.clone();
    non_executable_text[68..72].copy_from_slice(&6u32.to_le_bytes());
    assert_eq!(
        validate_elf_executable(&non_executable_text, Architecture::X86_64),
        Err(ObjectError::InvalidStructure(
            "missing NCL executable segments"
        ))
    );

    let mut non_writable_metadata = valid;
    non_writable_metadata[64 + 56 + 4..64 + 56 + 8].copy_from_slice(&4u32.to_le_bytes());
    assert_eq!(
        validate_elf_executable(&non_writable_metadata, Architecture::X86_64),
        Err(ObjectError::InvalidStructure(
            "missing NCL executable segments"
        ))
    );
}

#[test]
fn mach_executable_requires_main_and_nonempty_metadata() {
    let x86_image = image(Architecture::X86_64);
    let valid =
        write_mach_executable(&x86_image, MachArchitecture::X86_64).expect("Mach executable");
    assert_eq!(
        validate_mach_executable(&valid, MachArchitecture::X86_64),
        Ok(())
    );

    let mut no_main = valid.clone();
    no_main[400..404].copy_from_slice(&0u32.to_le_bytes());
    assert_eq!(
        validate_mach_executable(&no_main, MachArchitecture::X86_64),
        Err(ObjectError::InvalidStructure(
            "missing NCL executable metadata"
        ))
    );

    let mut short_main = valid.clone();
    short_main[400..404].copy_from_slice(&0x8000_0028u32.to_le_bytes());
    short_main[404..408].copy_from_slice(&8u32.to_le_bytes());
    assert_eq!(
        validate_mach_executable(&short_main, MachArchitecture::X86_64),
        Err(ObjectError::InvalidStructure(
            "missing NCL executable metadata"
        ))
    );

    let mut no_metadata = valid;
    no_metadata[296..304].copy_from_slice(&0u64.to_le_bytes());
    assert_eq!(
        validate_mach_executable(&no_metadata, MachArchitecture::X86_64),
        Err(ObjectError::InvalidStructure(
            "missing NCL executable metadata"
        ))
    );

    assert_eq!(
        write_mach_executable(&image(Architecture::Aarch64), MachArchitecture::X86_64),
        Err(ObjectError::InvalidField {
            field: "architecture",
            value: 2,
        })
    );
}
