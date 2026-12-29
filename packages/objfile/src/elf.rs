use crate::{ObjectError, RelocKind, Relocation, Section, SectionId, SymbolRef};

#[cfg(test)]
#[path = "elf_coverage_tests.rs"]
mod coverage_tests;

/// ELF machine architecture.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ElfArchitecture {
    /// x86-64 ELF machine 62.
    X86_64,
    /// `AArch64` ELF machine 183.
    Aarch64,
}

/// ELF section category used by the object writer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ElfSectionKind {
    /// Executable code.
    Text,
    /// Read-only data.
    Rodata,
    /// NCL metadata.
    Metadata,
}

/// A section supplied to the ELF writer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ElfSection {
    /// Generic section identifier.
    pub id: SectionId,
    /// Section category.
    pub kind: ElfSectionKind,
    /// Section payload.
    pub bytes: Vec<u8>,
}

/// A symbol supplied to the ELF writer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ElfSymbol {
    /// Symbol name.
    pub name: String,
    /// Defining section, or `None` for undefined symbols.
    pub section: Option<SectionId>,
    /// Symbol value.
    pub value: u64,
    /// Whether the symbol is global.
    pub global: bool,
}

/// A relocatable ELF64 object description.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ElfObject {
    /// Target machine.
    pub architecture: ElfArchitecture,
    /// Payload sections.
    pub sections: Vec<ElfSection>,
    /// Relocation records.
    pub relocations: Vec<Relocation>,
    /// Local and global symbols.
    pub symbols: Vec<ElfSymbol>,
}

impl ElfObject {
    /// Writes a relocatable ELF64 object containing the NCL sections and relocations.
    ///
    /// # Errors
    ///
    /// Returns an error when a section, symbol, or relocation cannot be represented.
    pub fn write(&self) -> Result<Vec<u8>, ObjectError> {
        validate_input(self)?;
        let machine = match self.architecture {
            ElfArchitecture::X86_64 => 62u16,
            ElfArchitecture::Aarch64 => 183,
        };
        let names = [
            "",
            ".text",
            ".rodata",
            ".ncl",
            ".rela.text",
            ".rela.rodata",
            ".rela.ncl",
            ".symtab",
            ".strtab",
            ".shstrtab",
        ];
        let mut shstr = vec![0];
        let mut name_offsets = Vec::new();
        for name in names.iter().skip(1) {
            name_offsets.push(u32::try_from(shstr.len()).map_err(|_| {
                ObjectError::InvalidField {
                    field: "section name table size",
                    value: u64::MAX,
                }
            })?);
            shstr.extend_from_slice(name.as_bytes());
            shstr.push(0);
        }
        let mut symbols: Vec<ElfSymbol> =
            self.symbols.iter().filter(|s| !s.global).cloned().collect();
        let first_global = symbols
            .len()
            .checked_add(1)
            .ok_or(ObjectError::InvalidField {
                field: "symbol count",
                value: u64::MAX,
            })?;
        symbols.extend(self.symbols.iter().filter(|s| s.global).cloned());
        for relocation in &self.relocations {
            if let SymbolRef::External(name) = &relocation.symbol
                && !symbols.iter().any(|s| s.global && s.name == *name)
            {
                symbols.push(ElfSymbol {
                    name: name.clone(),
                    section: None,
                    value: 0,
                    global: true,
                });
            }
        }
        let mut strtab = vec![0];
        let mut symbol_names = Vec::new();
        for symbol in &symbols {
            symbol_names.push(u32::try_from(strtab.len()).map_err(|_| {
                ObjectError::InvalidField {
                    field: "string table size",
                    value: u64::MAX,
                }
            })?);
            strtab.extend_from_slice(symbol.name.as_bytes());
            strtab.push(0);
        }
        let mut out = vec![0; 64];
        let mut ranges = [(0u64, 0u64); 10];
        for (index, kind) in [
            ElfSectionKind::Text,
            ElfSectionKind::Rodata,
            ElfSectionKind::Metadata,
        ]
        .iter()
        .enumerate()
        {
            if let Some(section) = self.sections.iter().find(|section| section.kind == *kind) {
                align(&mut out, 8);
                ranges[index + 1] = (out.len() as u64, section.bytes.len() as u64);
                out.extend_from_slice(&section.bytes);
            }
        }
        let section_id = |kind| self.sections.iter().find(|s| s.kind == kind).map(|s| s.id);
        let (rela_text, rela_rodata, rela_ncl) = (
            encode_rela(self, &symbols, section_id(ElfSectionKind::Text), machine)?,
            encode_rela(self, &symbols, section_id(ElfSectionKind::Rodata), machine)?,
            encode_rela(
                self,
                &symbols,
                section_id(ElfSectionKind::Metadata),
                machine,
            )?,
        );
        align(&mut out, 8);
        ranges[4] = (out.len() as u64, rela_text.len() as u64);
        out.extend_from_slice(&rela_text);
        align(&mut out, 8);
        ranges[5] = (out.len() as u64, rela_rodata.len() as u64);
        out.extend_from_slice(&rela_rodata);
        align(&mut out, 8);
        ranges[6] = (out.len() as u64, rela_ncl.len() as u64);
        out.extend_from_slice(&rela_ncl);
        finish_elf(ElfFinish {
            object: self,
            out,
            ranges,
            name_offsets,
            strtab,
            shstr,
            symbol_names,
            symbols,
            first_global,
            machine,
        })
    }
}

struct ElfFinish<'a> {
    object: &'a ElfObject,
    out: Vec<u8>,
    ranges: [(u64, u64); 10],
    name_offsets: Vec<u32>,
    strtab: Vec<u8>,
    shstr: Vec<u8>,
    symbol_names: Vec<u32>,
    symbols: Vec<ElfSymbol>,
    first_global: usize,
    machine: u16,
}

fn finish_elf(finish: ElfFinish<'_>) -> Result<Vec<u8>, ObjectError> {
    let ElfFinish {
        object,
        mut out,
        mut ranges,
        name_offsets,
        strtab,
        shstr,
        symbol_names,
        symbols,
        first_global,
        machine,
    } = finish;
    let mut symtab = vec![0; 24];
    for (index, symbol) in symbols.iter().enumerate() {
        let mut entry = [0; 24];
        entry[0..4].copy_from_slice(&symbol_names[index].to_le_bytes());
        entry[4] = if symbol.global { 0x10 } else { 0 };
        entry[6..8].copy_from_slice(&u16::from(symbol_section(object, symbol)).to_le_bytes());
        entry[8..16].copy_from_slice(&symbol.value.to_le_bytes());
        symtab.extend_from_slice(&entry);
    }
    align(&mut out, 8);
    ranges[7] = (out.len() as u64, symtab.len() as u64);
    out.extend_from_slice(&symtab);
    ranges[8] = (out.len() as u64, strtab.len() as u64);
    out.extend_from_slice(&strtab);
    ranges[9] = (out.len() as u64, shstr.len() as u64);
    out.extend_from_slice(&shstr);
    align(&mut out, 8);
    let shoff = out.len() as u64;
    out.extend_from_slice(&[0; 64]);
    for index in 1..10 {
        write_section_header(&mut out, &ranges, &name_offsets, index, first_global)?;
    }
    out[0..4].copy_from_slice(b"\x7fELF");
    out[4] = 2;
    out[5] = 1;
    out[6] = 1;
    out[16..18].copy_from_slice(&1u16.to_le_bytes());
    out[18..20].copy_from_slice(&machine.to_le_bytes());
    out[20..24].copy_from_slice(&1u32.to_le_bytes());
    out[40..48].copy_from_slice(&shoff.to_le_bytes());
    out[58..60].copy_from_slice(&64u16.to_le_bytes());
    out[60..62].copy_from_slice(&10u16.to_le_bytes());
    out[62..64].copy_from_slice(&9u16.to_le_bytes());
    Ok(out)
}

fn write_section_header(
    out: &mut Vec<u8>,
    ranges: &[(u64, u64); 10],
    names: &[u32],
    index: usize,
    symbols: usize,
) -> Result<(), ObjectError> {
    let (ty, flags, link, info, align_value, entsize): (u32, u64, u32, u32, u64, u64) = match index
    {
        1 => (1, 6, 0, 0, 16, 0),
        2 => (1, 2, 0, 0, 1, 0),
        3 => (1, 0, 0, 0, 1, 0),
        4 => (4, 0, 7, 1, 8, 24),
        5 => (4, 0, 7, 2, 8, 24),
        6 => (4, 0, 7, 3, 8, 24),
        7 => (
            2,
            0,
            8,
            u32::try_from(symbols).map_err(|_| ObjectError::InvalidField {
                field: "symbol count",
                value: u64::MAX,
            })?,
            8,
            24,
        ),
        _ => (3, 0, 0, 0, 1, 0),
    };
    let mut sh = [0; 64];
    sh[0..4].copy_from_slice(&names[index - 1].to_le_bytes());
    sh[4..8].copy_from_slice(&ty.to_le_bytes());
    sh[8..16].copy_from_slice(&flags.to_le_bytes());
    sh[24..32].copy_from_slice(&ranges[index].0.to_le_bytes());
    sh[32..40].copy_from_slice(&ranges[index].1.to_le_bytes());
    sh[40..44].copy_from_slice(&link.to_le_bytes());
    sh[44..48].copy_from_slice(&info.to_le_bytes());
    sh[48..56].copy_from_slice(&align_value.to_le_bytes());
    sh[56..64].copy_from_slice(&entsize.to_le_bytes());
    out.extend_from_slice(&sh);
    Ok(())
}

/// Validates an ELF64 relocatable object header and section table.
///
/// # Errors
///
/// Returns an error when the header, machine, or section table is malformed.
pub fn validate_elf(bytes: &[u8], architecture: ElfArchitecture) -> Result<(), ObjectError> {
    if bytes.len() < 64 {
        return Err(ObjectError::Truncated {
            offset: bytes.len(),
            needed: 64,
        });
    }
    if &bytes[..4] != b"\x7fELF" || bytes[4] != 2 || bytes[5] != 1 || bytes[6] != 1 {
        return Err(ObjectError::InvalidStructure(
            "not a little-endian ELF64 file",
        ));
    }
    let machine = u16::from_le_bytes([bytes[18], bytes[19]]);
    let expected = match architecture {
        ElfArchitecture::X86_64 => 62,
        ElfArchitecture::Aarch64 => 183,
    };
    if machine != expected {
        return Err(ObjectError::InvalidField {
            field: "ELF machine",
            value: u64::from(machine),
        });
    }
    let section_count = usize::from(u16::from_le_bytes([bytes[60], bytes[61]]));
    if u16::from_le_bytes([bytes[58], bytes[59]]) != 64 || section_count == 0 {
        return Err(ObjectError::InvalidStructure("invalid ELF section table"));
    }
    let shoff = crate::types::target_usize(
        u64::from_le_bytes(
            bytes[40..48]
                .try_into()
                .map_err(|_| ObjectError::Truncated {
                    offset: 40,
                    needed: 8,
                })?,
        ),
        "section offset",
        u64::MAX,
    )?;
    let table_size = section_count * 64;
    if shoff
        .checked_add(table_size)
        .as_ref()
        .is_none_or(|end| *end > bytes.len())
    {
        return Err(ObjectError::OutOfBounds {
            section: "ELF section table",
            offset: shoff as u64,
            size: table_size as u64,
        });
    }
    Ok(())
}

/// Stateless ELF validator.
#[derive(Clone, Copy, Debug, Default)]
pub struct ElfReader;

impl ElfReader {
    /// Validates an ELF object for the requested architecture.
    ///
    /// # Errors
    ///
    /// Returns an error when the object is malformed or targets another machine.
    pub fn validate(bytes: &[u8], architecture: ElfArchitecture) -> Result<(), ObjectError> {
        validate_elf(bytes, architecture)
    }
}

fn validate_input(object: &ElfObject) -> Result<(), ObjectError> {
    for section in &object.sections {
        if section.bytes.len() > u32::MAX as usize {
            return Err(ObjectError::InvalidField {
                field: "section size",
                value: section.bytes.len() as u64,
            });
        }
    }
    for relocation in &object.relocations {
        let section = object
            .sections
            .iter()
            .find(|section| section.id == relocation.section)
            .ok_or(ObjectError::InvalidReference {
                kind: "section",
                index: relocation.section.0 as usize,
            })?;
        if usize::try_from(relocation.offset).map_or(true, |offset| offset >= section.bytes.len())
            && !section.bytes.is_empty()
        {
            return Err(ObjectError::OutOfBounds {
                section: "relocation",
                offset: u64::from(relocation.offset),
                size: 1,
            });
        }
        if let SymbolRef::Local(index) = relocation.symbol
            && usize::try_from(index).map_or(true, |i| i >= object.symbols.len())
        {
            return Err(ObjectError::InvalidReference {
                kind: "symbol",
                index: index as usize,
            });
        }
    }
    Ok(())
}

fn encode_rela(
    object: &ElfObject,
    symbols: &[ElfSymbol],
    target: Option<SectionId>,
    machine: u16,
) -> Result<Vec<u8>, ObjectError> {
    let mut out = Vec::new();
    for relocation in object
        .relocations
        .iter()
        .filter(|r| Some(r.section) == target)
    {
        let typ = elf_type(relocation.kind, machine)?;
        let symbol = match relocation.symbol {
            SymbolRef::Local(index) => {
                let original = &object.symbols[index as usize];
                let position = object.symbols[..index as usize]
                    .iter()
                    .filter(|s| s.global == original.global)
                    .count();
                let base = if original.global {
                    symbols.iter().take_while(|s| !s.global).count()
                } else {
                    0
                };
                u32::try_from(base + position + 1).map_err(|_| ObjectError::InvalidField {
                    field: "symbol count",
                    value: u64::MAX,
                })?
            }
            SymbolRef::External(ref name) => {
                let position = symbols
                    .iter()
                    .position(|s| s.global && s.name == *name)
                    .ok_or(ObjectError::InvalidStructure("missing external symbol"))?;
                u32::try_from(position + 1).map_err(|_| ObjectError::InvalidField {
                    field: "symbol count",
                    value: u64::MAX,
                })?
            }
        };
        let info = (u64::from(symbol) << 32) | u64::from(typ);
        out.extend_from_slice(&u64::from(relocation.offset).to_le_bytes());
        out.extend_from_slice(&info.to_le_bytes());
        out.extend_from_slice(&relocation.addend.to_le_bytes());
    }
    Ok(out)
}
const fn elf_type(kind: RelocKind, machine: u16) -> Result<u32, ObjectError> {
    match (machine, kind) {
        (62, RelocKind::Abs64 | RelocKind::CodeEntry | RelocKind::ExternalSymbol) => Ok(1),
        (62, RelocKind::PcRel32) => Ok(2),
        (62, RelocKind::Plt32) => Ok(4),
        (183, RelocKind::Abs64 | RelocKind::CodeEntry | RelocKind::ExternalSymbol) => Ok(257),
        (183, RelocKind::Branch26) => Ok(283),
        (183, RelocKind::Adrp21) => Ok(275),
        (183, RelocKind::Add12) => Ok(277),
        (183, RelocKind::CondBranch19) => Ok(280),
        _ => Err(ObjectError::UnsupportedRelocation(kind)),
    }
}
fn symbol_section(object: &ElfObject, symbol: &ElfSymbol) -> u8 {
    symbol
        .section
        .and_then(|id| object.sections.iter().find(|section| section.id == id))
        .map_or(0, |section| match section.kind {
            ElfSectionKind::Text => 1,
            ElfSectionKind::Rodata => 2,
            ElfSectionKind::Metadata => 3,
        })
}
fn align(bytes: &mut Vec<u8>, alignment: usize) {
    let padding = (alignment - bytes.len() % alignment) % alignment;
    bytes.resize(bytes.len() + padding, 0);
}

/// Converts generic sections into ELF section descriptions.
#[must_use]
pub fn sections_from_generic(sections: &[Section]) -> Vec<ElfSection> {
    sections
        .iter()
        .map(|section| ElfSection {
            id: section.id,
            kind: match section.name.as_str() {
                ".text" => ElfSectionKind::Text,
                ".ncl" => ElfSectionKind::Metadata,
                _ => ElfSectionKind::Rodata,
            },
            bytes: section.bytes.clone(),
        })
        .collect()
}
