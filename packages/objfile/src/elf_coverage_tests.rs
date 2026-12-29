use super::*;

fn object() -> ElfObject {
    ElfObject {
        architecture: ElfArchitecture::X86_64,
        sections: vec![ElfSection {
            id: SectionId(1),
            kind: ElfSectionKind::Text,
            bytes: vec![0xc3],
        }],
        relocations: vec![],
        symbols: vec![],
    }
}

#[test]
fn local_global_and_external_relocations_keep_their_symbols() {
    let mut value = object();
    value.sections.extend([
        ElfSection {
            id: SectionId(2),
            kind: ElfSectionKind::Rodata,
            bytes: vec![0; 8],
        },
        ElfSection {
            id: SectionId(3),
            kind: ElfSectionKind::Metadata,
            bytes: vec![0; 8],
        },
    ]);
    value.symbols = vec![
        ElfSymbol {
            name: "global".into(),
            section: Some(SectionId(3)),
            value: 0,
            global: true,
        },
        ElfSymbol {
            name: "local".into(),
            section: Some(SectionId(2)),
            value: 0,
            global: false,
        },
    ];
    value.relocations = vec![
        Relocation {
            section: SectionId(1),
            offset: 0,
            kind: RelocKind::Abs64,
            symbol: SymbolRef::Local(0),
            addend: 0,
        },
        Relocation {
            section: SectionId(1),
            offset: 0,
            kind: RelocKind::Abs64,
            symbol: SymbolRef::Local(1),
            addend: 0,
        },
        Relocation {
            section: SectionId(1),
            offset: 0,
            kind: RelocKind::Abs64,
            symbol: SymbolRef::External("outside".into()),
            addend: 0,
        },
    ];
    let (symbols, first_global) = prepare_symbols(&value);
    assert_eq!(first_global, 2);
    assert_eq!(symbol_section(&value, &symbols[0]), 2);
    assert_eq!(symbol_section(&value, &symbols[1]), 3);
    assert_eq!(symbol_section(&value, &symbols[2]), 0);
    let encoded = encode_rela(&value, &symbols, Some(SectionId(1)), 62);
    assert!(encoded.is_ok());
    let Ok(encoded) = encoded else { return };
    for (index, expected) in [2_u32, 1, 3].into_iter().enumerate() {
        assert_eq!(
            &encoded[index * 24 + 12..index * 24 + 16],
            &expected.to_le_bytes()
        );
    }
}

#[test]
fn unsupported_relocations_in_data_sections_are_rejected() {
    for kind in [ElfSectionKind::Rodata, ElfSectionKind::Metadata] {
        let mut value = object();
        value.sections.push(ElfSection {
            id: SectionId(2),
            kind,
            bytes: vec![0; 8],
        });
        value.relocations.push(Relocation {
            section: SectionId(2),
            offset: 0,
            kind: RelocKind::Branch26,
            symbol: SymbolRef::External("outside".into()),
            addend: 0,
        });
        assert_eq!(
            value.write(),
            Err(ObjectError::UnsupportedRelocation(RelocKind::Branch26))
        );
    }
}

#[test]
fn private_elf_mapping_covers_target_types_and_symbols() {
    for kind in [
        RelocKind::Abs64,
        RelocKind::CodeEntry,
        RelocKind::ExternalSymbol,
    ] {
        assert_eq!(elf_type(kind, 62), Ok(1));
        assert_eq!(elf_type(kind, 183), Ok(257));
    }
    assert_eq!(elf_type(RelocKind::PcRel32, 62), Ok(2));
    assert_eq!(elf_type(RelocKind::Plt32, 62), Ok(4));
    assert_eq!(elf_type(RelocKind::Branch26, 183), Ok(283));
    assert_eq!(elf_type(RelocKind::Adrp21, 183), Ok(275));
    assert_eq!(elf_type(RelocKind::Add12, 183), Ok(277));
    assert_eq!(elf_type(RelocKind::CondBranch19, 183), Ok(280));
    assert_eq!(
        elf_type(RelocKind::Branch26, 62),
        Err(ObjectError::UnsupportedRelocation(RelocKind::Branch26))
    );
    assert_eq!(
        symbol_section(
            &object(),
            &ElfSymbol {
                name: "missing".into(),
                section: None,
                value: 0,
                global: false,
            }
        ),
        0
    );
}

#[test]
fn empty_elf_sections_allow_zero_offset_relocations() {
    let mut value = object();
    value.sections[0].bytes.clear();
    value.relocations.push(Relocation {
        section: SectionId(1),
        offset: u32::MAX,
        kind: RelocKind::Abs64,
        symbol: SymbolRef::External("loader".into()),
        addend: 0,
    });
    assert!(value.write().is_ok());
}

#[test]
fn private_section_header_rejects_unrepresentable_symbol_count() {
    assert_eq!(
        write_section_header(&mut Vec::new(), &[(0, 0); 10], &[0; 9], 7, usize::MAX,),
        Err(ObjectError::InvalidField {
            field: "symbol count",
            value: u64::MAX,
        })
    );
}

#[test]
fn private_section_header_rejects_missing_name_or_range() {
    assert_eq!(
        write_section_header(&mut Vec::new(), &[(0, 0); 10], &[], 1, 1),
        Err(ObjectError::InvalidStructure("missing section name"))
    );
    assert_eq!(
        write_section_header(&mut Vec::new(), &[(0, 0); 10], &[0; 10], 10, 1),
        Err(ObjectError::InvalidStructure("missing section range"))
    );
}

#[test]
fn elf_field_helpers_reject_out_of_bounds() {
    let mut bytes = [0; 2];
    assert_eq!(
        write_field(&mut bytes, 1, &[1, 2]),
        Err(ObjectError::InvalidStructure("ELF field out of bounds"))
    );
    assert_eq!(
        read_field::<2>(&bytes, 1),
        Err(ObjectError::Truncated {
            offset: 1,
            needed: 2
        })
    );
    assert_eq!(
        read_field::<8>(&bytes, 1),
        Err(ObjectError::Truncated {
            offset: 1,
            needed: 8
        })
    );
}

#[test]
fn private_relocation_encoder_rejects_missing_local_symbol() {
    let mut value = object();
    value.relocations.push(Relocation {
        section: SectionId(1),
        offset: 0,
        kind: RelocKind::Abs64,
        symbol: SymbolRef::Local(0),
        addend: 0,
    });
    assert_eq!(
        encode_rela(&value, &[], Some(SectionId(1)), 62),
        Err(ObjectError::InvalidReference {
            kind: "symbol",
            index: 0
        })
    );
}

#[test]
fn elf_finish_rejects_missing_symbol_name() {
    let value = object();
    let symbol = ElfSymbol {
        name: "x".into(),
        section: None,
        value: 0,
        global: false,
    };
    assert_eq!(
        finish_elf(ElfFinish {
            object: &value,
            out: vec![0; 64],
            ranges: [(0, 0); 10],
            name_offsets: vec![0; 9],
            strtab: vec![0],
            shstr: vec![0],
            symbol_names: vec![],
            symbols: vec![symbol],
            first_global: 2,
            machine: 62,
        }),
        Err(ObjectError::InvalidStructure("missing symbol name"))
    );
}

#[test]
fn private_elf_helpers_write_all_section_header_kinds() {
    let mut bytes = Vec::new();
    let ranges = [(0, 0); 10];
    let names: Vec<u32> = (0..9).collect();
    for index in 1..10 {
        assert_eq!(
            write_section_header(&mut bytes, &ranges, &names, index, 1),
            Ok(())
        );
    }
    assert_eq!(bytes.len(), 9 * 64);
    assert_eq!(&bytes[64..68], &1u32.to_le_bytes());
    assert_eq!(&bytes[4 * 64..4 * 64 + 4], &4u32.to_le_bytes());
    assert_eq!(&bytes[6 * 64 + 4..6 * 64 + 8], &2u32.to_le_bytes());
}

#[test]
fn private_elf_writer_round_trip_contains_symbols_and_sections() {
    let value = ElfObject {
        architecture: ElfArchitecture::Aarch64,
        sections: vec![
            ElfSection {
                id: SectionId(1),
                kind: ElfSectionKind::Text,
                bytes: vec![1, 2],
            },
            ElfSection {
                id: SectionId(2),
                kind: ElfSectionKind::Rodata,
                bytes: vec![3],
            },
            ElfSection {
                id: SectionId(3),
                kind: ElfSectionKind::Metadata,
                bytes: vec![4],
            },
        ],
        relocations: vec![Relocation {
            section: SectionId(3),
            offset: 0,
            kind: RelocKind::Abs64,
            symbol: SymbolRef::Local(0),
            addend: 9,
        }],
        symbols: vec![ElfSymbol {
            name: "entry".into(),
            section: Some(SectionId(1)),
            value: 0,
            global: true,
        }],
    };
    let result = value.write();
    assert!(result.is_ok());
    let Ok(bytes) = result else { return };
    assert_eq!(
        ElfReader::validate(&bytes, ElfArchitecture::Aarch64),
        Ok(())
    );
    assert!(bytes.windows(5).any(|window| window == b"entry"));
}
