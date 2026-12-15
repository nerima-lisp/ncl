#![expect(
    clippy::expect_used,
    reason = "The test constructs valid instruction streams and asserts their bytes."
)]

use super::*;

#[test]
fn heap_constant_offsets_encode_across_scaled_load_boundary() {
    for index in [0_u32, 4093, 4094, 4095, 8189] {
        let mut assembler = Assembler::new();
        load_heap_constant(&mut assembler, ncl_ir::ConstantIndex(index))
            .expect("heap constant offset encodes");
        let bytes = assembler.finish().expect("assembler finishes").bytes;
        let words: Vec<_> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(u32::from_le_bytes)
            .collect();
        let load = *words.last().expect("load instruction");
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
}
