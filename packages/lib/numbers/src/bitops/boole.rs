use crate::arithmetic::{Integer, arbitrary_integer, arbitrary_integer_word};

use super::{
    BuiltinArgs, MultipleValues, ObjectError, Runtime, ThreadContext, Word, ash, byte,
    byte_position, byte_size, deposit_field, dpb, integer_length, ldb, ldb_test, logand, logandc1,
    logandc2, logbitp, logcount, logeqv, logior, lognand, lognor, lognot, logorc1, logorc2,
    logtest, logxor, mask_field,
};
use crate::arithmetic::{Required, diagnose_arguments};

pub const BOOLE_CLR: i64 = 0;
pub const BOOLE_1: i64 = 10;
pub const BOOLE_2: i64 = 12;
pub const BOOLE_C1: i64 = 5;
pub const BOOLE_C2: i64 = 3;
pub const BOOLE_AND: i64 = 8;
pub const BOOLE_IOR: i64 = 14;
pub const BOOLE_XOR: i64 = 6;
pub const BOOLE_EQV: i64 = 9;
pub const BOOLE_NAND: i64 = 7;
pub const BOOLE_NOR: i64 = 1;
pub const BOOLE_ANDC1: i64 = 4;
pub const BOOLE_ANDC2: i64 = 2;
pub const BOOLE_ORC1: i64 = 13;
pub const BOOLE_ORC2: i64 = 11;
pub const BOOLE_SET: i64 = 15;

pub fn boole(
    runtime: &Runtime,
    ctx: &mut ThreadContext,
    args: &[Word],
    _: &mut MultipleValues,
) -> Result<Word, ObjectError> {
    let [opcode, a, b] = args else {
        return Err(ObjectError::TypeError);
    };
    let opcode = arbitrary_integer(ctx, *opcode)?
        .to_i128()
        .and_then(|value| i64::try_from(value).ok())
        .ok_or(ObjectError::TypeError)?;
    let a = arbitrary_integer(ctx, *a)?;
    let b = arbitrary_integer(ctx, *b)?;
    let result = match opcode {
        BOOLE_CLR => Integer::ZERO,
        BOOLE_1 => a,
        BOOLE_2 => b,
        BOOLE_C1 => !a,
        BOOLE_C2 => !b,
        BOOLE_AND => a & b,
        BOOLE_IOR => a | b,
        BOOLE_XOR => a ^ b,
        BOOLE_EQV => !(a ^ b),
        BOOLE_NAND => !(a & b),
        BOOLE_NOR => !(a | b),
        BOOLE_ANDC1 => !a & b,
        BOOLE_ANDC2 => a & !b,
        BOOLE_ORC1 => !a | b,
        BOOLE_ORC2 => a | !b,
        BOOLE_SET => Integer::from_i128(-1),
        _ => return Err(ObjectError::TypeError),
    };
    arbitrary_integer_word(ctx, runtime, result)
}

macro_rules! typed_dispatch {
    ($name:ident, $legacy:ident) => {
        pub fn $name(
            ctx: &mut ThreadContext,
            runtime: &Runtime,
            args: &BuiltinArgs<'_>,
            values: &mut MultipleValues,
        ) -> Result<Word, ObjectError> {
            $legacy(runtime, ctx, args.as_slice(), values)
        }
    };
}

macro_rules! typed_integer_dispatch {
    ($name:ident, $legacy:ident) => {
        pub fn $name(
            ctx: &mut ThreadContext,
            runtime: &Runtime,
            args: &BuiltinArgs<'_>,
            values: &mut MultipleValues,
        ) -> Result<Word, ObjectError> {
            let result = $legacy(runtime, ctx, args.as_slice(), values);
            diagnose_arguments(ctx, runtime, args.as_slice(), Required::Integer, result)
        }
    };
}

typed_integer_dispatch!(typed_logand, logand);
typed_integer_dispatch!(typed_logior, logior);
typed_integer_dispatch!(typed_logxor, logxor);
typed_integer_dispatch!(typed_lognot, lognot);
typed_integer_dispatch!(typed_logeqv, logeqv);
typed_integer_dispatch!(typed_lognand, lognand);
typed_integer_dispatch!(typed_lognor, lognor);
typed_integer_dispatch!(typed_logandc1, logandc1);
typed_integer_dispatch!(typed_logandc2, logandc2);
typed_integer_dispatch!(typed_logorc1, logorc1);
typed_integer_dispatch!(typed_logorc2, logorc2);
typed_integer_dispatch!(typed_logtest, logtest);
typed_integer_dispatch!(typed_logbitp, logbitp);
typed_integer_dispatch!(typed_logcount, logcount);
typed_integer_dispatch!(typed_integer_length, integer_length);
typed_integer_dispatch!(typed_ash, ash);
typed_dispatch!(typed_byte, byte);
typed_dispatch!(typed_byte_size, byte_size);
typed_dispatch!(typed_byte_position, byte_position);
typed_dispatch!(typed_ldb, ldb);
typed_dispatch!(typed_dpb, dpb);
typed_dispatch!(typed_ldb_test, ldb_test);
typed_dispatch!(typed_mask_field, mask_field);
typed_dispatch!(typed_deposit_field, deposit_field);
typed_integer_dispatch!(typed_boole, boole);
