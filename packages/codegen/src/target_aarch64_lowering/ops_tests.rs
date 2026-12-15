use super::*;

#[test]
fn heap_constant_offsets_encode_across_scaled_load_boundary()
-> Result<(), Box<dyn std::error::Error>> {
    for index in [0_u32, 4093, 4094, 4095, 8189, 8190, 100_000] {
        let mut assembler = Assembler::new();
        load_heap_constant(&mut assembler, ncl_ir::ConstantIndex(index))?;
        let bytes = assembler.finish()?.bytes;
        let words: Vec<_> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(u32::from_le_bytes)
            .collect();
        let load = *words.last().ok_or("load instruction is missing")?;
        assert_eq!(load & 0xffc0_03ff, 0xf940_0210);
        let low = ((load >> 10) & 0xfff) * 8;
        let high = if index >= 4094 {
            let add = words[words.len() - 2];
            assert_eq!(add & 0xffc0_03ff, 0x9140_0210);
            ((add >> 10) & 0xfff) * 4096
        } else {
            0
        };
        assert_eq!(high + low, (index + 2) * 8);
    }
    Ok(())
}

#[test]
fn heap_constant_index_beyond_the_adjust_range_is_rejected() {
    let mut assembler = Assembler::new();
    for index in [2_100_000_u32, 40_000_000, u32::MAX] {
        let result = load_heap_constant(&mut assembler, ncl_ir::ConstantIndex(index));
        assert!(
            matches!(result, Err(CodegenError::FrameOverflow)),
            "{index}: {result:?}"
        );
    }
}
