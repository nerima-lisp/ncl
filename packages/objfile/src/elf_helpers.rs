use super::{ElfObject, ElfSectionKind, ElfSymbol, ObjectError};

pub(super) fn symbol_section(object: &ElfObject, symbol: &ElfSymbol) -> u8 {
    symbol
        .section
        .and_then(|id| object.sections.iter().find(|section| section.id == id))
        .map_or(0, |section| match section.kind {
            ElfSectionKind::Text => 1,
            ElfSectionKind::Rodata => 2,
            ElfSectionKind::Metadata => 3,
        })
}

pub(super) fn align(bytes: &mut Vec<u8>, alignment: usize) {
    let padding = (alignment - bytes.len() % alignment) % alignment;
    bytes.resize(bytes.len() + padding, 0);
}

pub(super) fn elf_size(value: usize) -> Result<u64, ObjectError> {
    u64::try_from(value).map_err(|_| ObjectError::InvalidStructure("ELF size too large"))
}

pub(super) fn write_field(
    bytes: &mut [u8],
    offset: usize,
    value: &[u8],
) -> Result<(), ObjectError> {
    let field = bytes
        .get_mut(offset..)
        .and_then(|tail| tail.get_mut(..value.len()))
        .ok_or(ObjectError::InvalidStructure("ELF field out of bounds"))?;
    field.copy_from_slice(value);
    Ok(())
}

pub(super) fn read_field<const N: usize>(
    bytes: &[u8],
    offset: usize,
) -> Result<[u8; N], ObjectError> {
    bytes
        .get(offset..)
        .and_then(|tail| tail.first_chunk::<N>())
        .copied()
        .ok_or(ObjectError::Truncated { offset, needed: N })
}
