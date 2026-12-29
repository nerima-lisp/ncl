//! ELF writer and validator coverage.
#![expect(
    clippy::expect_used,
    clippy::redundant_clone,
    reason = "The object fixture is cloned for an independent mutation, while expect reports invalid fixture setup at the assertion site."
)]

use ncl_objfile::*;

fn object() -> ElfObject {
    ElfObject {
        architecture: ElfArchitecture::X86_64,
        sections: vec![ElfSection {
            id: SectionId(1),
            kind: ElfSectionKind::Text,
            bytes: vec![0xc3; 8],
        }],
        relocations: vec![],
        symbols: vec![ElfSymbol {
            name: "entry".into(),
            section: Some(SectionId(1)),
            value: 0,
            global: true,
        }],
    }
}

#[test]
fn elf_symbol_references_output_section_index() {
    let mut input = object();
    input.sections[0].kind = ElfSectionKind::Metadata;
    let bytes = input.write().expect("valid ELF");
    let shoff = usize::try_from(u64::from_le_bytes(
        bytes[40..48].try_into().expect("section offset"),
    ))
    .expect("section offset fits usize");
    let symtab = usize::try_from(u64::from_le_bytes(
        bytes[shoff + 7 * 64 + 24..shoff + 7 * 64 + 32]
            .try_into()
            .expect("symbol offset"),
    ))
    .expect("symbol offset fits usize");
    assert_eq!(&bytes[symtab + 24 + 5..symtab + 24 + 8], &[0, 3, 0]);
}

#[test]
fn elf_relocates_rodata_to_external_symbol() {
    let mut input = object();
    input.sections.push(ElfSection {
        id: SectionId(2),
        kind: ElfSectionKind::Rodata,
        bytes: vec![0; 8],
    });
    input.symbols.push(ElfSymbol {
        name: "local".into(),
        section: Some(SectionId(1)),
        value: 0,
        global: false,
    });
    input.relocations.push(Relocation {
        section: SectionId(1),
        offset: 0,
        kind: RelocKind::Abs64,
        symbol: SymbolRef::Local(1),
        addend: 0,
    });
    input.relocations.push(Relocation {
        section: SectionId(2),
        offset: 0,
        kind: RelocKind::Abs64,
        symbol: SymbolRef::External("loader".into()),
        addend: 0,
    });
    let bytes = input.write().expect("valid ELF");
    let shoff = usize::try_from(u64::from_le_bytes(
        bytes[40..48].try_into().expect("section offset"),
    ))
    .expect("section offset fits usize");
    let count = u16::from_le_bytes(bytes[60..62].try_into().expect("section count")) as usize;
    let shstr = u16::from_le_bytes(bytes[62..64].try_into().expect("string section")) as usize;
    let names = usize::try_from(u64::from_le_bytes(
        bytes[shoff + shstr * 64 + 24..shoff + shstr * 64 + 32]
            .try_into()
            .expect("string offset"),
    ))
    .expect("string offset fits usize");
    let header = (1..count)
        .map(|i| shoff + i * 64)
        .find(|&at| {
            let name = u32::from_le_bytes(bytes[at..at + 4].try_into().expect("name")) as usize;
            bytes[names + name..].starts_with(b".rela.rodata\0")
        })
        .expect("rodata relocation section");
    let offset = usize::try_from(u64::from_le_bytes(
        bytes[header + 24..header + 32]
            .try_into()
            .expect("relocation offset"),
    ))
    .expect("relocation offset fits usize");
    let info = u64::from_le_bytes(
        bytes[offset + 8..offset + 16]
            .try_into()
            .expect("relocation info"),
    );
    assert_eq!(info >> 32, 3);
    assert_eq!(
        u32::from_le_bytes(bytes[header + 44..header + 48].try_into().expect("target")),
        2
    );
    let symtab = shoff + 7 * 64;
    assert_eq!(
        u32::from_le_bytes(
            bytes[symtab + 44..symtab + 48]
                .try_into()
                .expect("first global")
        ),
        2
    );
    let symtab_offset = usize::try_from(u64::from_le_bytes(
        bytes[symtab + 24..symtab + 32]
            .try_into()
            .expect("symbol table"),
    ))
    .expect("offset fits usize");
    let strtab = shoff + 8 * 64;
    let strtab_offset = usize::try_from(u64::from_le_bytes(
        bytes[strtab + 24..strtab + 32]
            .try_into()
            .expect("string table"),
    ))
    .expect("offset fits usize");
    let name_offset = u32::from_le_bytes(
        bytes[symtab_offset + 3 * 24..symtab_offset + 3 * 24 + 4]
            .try_into()
            .expect("external name"),
    ) as usize;
    assert!(bytes[strtab_offset + name_offset..].starts_with(b"loader\0"));
    let text_rela = shoff + 4 * 64;
    let text_offset = usize::try_from(u64::from_le_bytes(
        bytes[text_rela + 24..text_rela + 32]
            .try_into()
            .expect("text relocation"),
    ))
    .expect("offset fits usize");
    let text_info = u64::from_le_bytes(
        bytes[text_offset + 8..text_offset + 16]
            .try_into()
            .expect("text relocation info"),
    );
    assert_eq!(text_info >> 32, 1);
}

#[test]
fn elf_input_validation_rejects_bad_relocations() {
    let mut invalid_section = object();
    invalid_section.relocations.push(Relocation {
        section: SectionId(9),
        offset: 0,
        kind: RelocKind::Abs64,
        symbol: SymbolRef::Local(0),
        addend: 0,
    });
    assert_eq!(
        invalid_section.write(),
        Err(ObjectError::InvalidReference {
            kind: "section",
            index: 9,
        })
    );

    let mut invalid_symbol = object();
    invalid_symbol.relocations.push(Relocation {
        section: SectionId(1),
        offset: 0,
        kind: RelocKind::Abs64,
        symbol: SymbolRef::Local(9),
        addend: 0,
    });
    assert_eq!(
        invalid_symbol.write(),
        Err(ObjectError::InvalidReference {
            kind: "symbol",
            index: 9,
        })
    );

    let mut invalid_offset = object();
    invalid_offset.relocations.push(Relocation {
        section: SectionId(1),
        offset: 8,
        kind: RelocKind::Abs64,
        symbol: SymbolRef::Local(0),
        addend: 0,
    });
    assert_eq!(
        invalid_offset.write(),
        Err(ObjectError::OutOfBounds {
            section: "relocation",
            offset: 8,
            size: 1,
        })
    );
}

#[test]
fn elf_relocation_kind_validation_is_target_specific() {
    let mut x86 = object();
    x86.relocations.push(Relocation {
        section: SectionId(1),
        offset: 0,
        kind: RelocKind::Branch26,
        symbol: SymbolRef::Local(0),
        addend: 0,
    });
    assert_eq!(
        x86.write(),
        Err(ObjectError::UnsupportedRelocation(RelocKind::Branch26))
    );

    let mut arm = object();
    arm.architecture = ElfArchitecture::Aarch64;
    arm.relocations = [
        RelocKind::Abs64,
        RelocKind::CodeEntry,
        RelocKind::ExternalSymbol,
        RelocKind::Branch26,
        RelocKind::Adrp21,
        RelocKind::Add12,
        RelocKind::CondBranch19,
    ]
    .into_iter()
    .map(|kind| Relocation {
        section: SectionId(1),
        offset: 0,
        kind,
        symbol: SymbolRef::External("loader".into()),
        addend: 1,
    })
    .collect();
    let bytes = arm.write().expect("AArch64 relocation set");
    assert_eq!(
        ElfReader::validate(&bytes, ElfArchitecture::Aarch64),
        Ok(())
    );
}

#[test]
fn elf_validator_checks_architecture_and_reader_alias() {
    let bytes = object().write().expect("valid ELF");
    assert_eq!(ElfReader::validate(&bytes, ElfArchitecture::X86_64), Ok(()));
    let mut previous_layout = bytes.clone();
    previous_layout[60..62].copy_from_slice(&9u16.to_le_bytes());
    previous_layout[62..64].copy_from_slice(&8u16.to_le_bytes());
    assert_eq!(
        ElfReader::validate(&previous_layout, ElfArchitecture::X86_64),
        Ok(())
    );
    assert_eq!(
        validate_elf(&bytes, ElfArchitecture::Aarch64),
        Err(ObjectError::InvalidField {
            field: "ELF machine",
            value: 62,
        })
    );
    assert_eq!(
        validate_elf(&bytes[..40], ElfArchitecture::X86_64),
        Err(ObjectError::Truncated {
            offset: 40,
            needed: 64,
        })
    );

    let mut table = bytes.clone();
    table[40..48].copy_from_slice(&u64::MAX.to_le_bytes());
    assert!(matches!(
        validate_elf(&table, ElfArchitecture::X86_64),
        Err(ObjectError::OutOfBounds {
            section: "ELF section table",
            ..
        })
    ));
}
