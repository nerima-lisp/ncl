use std::cell::Cell;
use std::collections::HashMap;

use ncl_arrays::{ArrayOptions, array_row_major_set, make_array, make_filled_vector};
use ncl_object::{
    ArrayElementType, HeapRootedWord, ObjectError, Package, Runtime as ObjectRuntime,
    ThreadContext, Word, make_bignum_from_limbs, make_complex, make_cons, make_double, make_ratio,
    make_simple_vector, make_specialized_array, make_string,
};

use crate::RuntimeError;

/// Materialize `constant`, whose operands are earlier entries of its table.
///
/// The caller keeps the `previous` cells rooted, so a collection updates them.
pub fn resolve_constant(
    ctx: &mut ThreadContext,
    runtime: &ObjectRuntime,
    constant: &ncl_ir::Constant,
    previous: &[Cell<Word>],
    uninterned_symbols: &mut HashMap<u32, HeapRootedWord>,
    literal_objects: &mut HashMap<u32, HeapRootedWord>,
) -> Result<Word, RuntimeError> {
    let resolved = |index: &ncl_ir::ConstantIndex| -> Result<Word, ObjectError> {
        previous
            .get(usize::try_from(index.0).map_err(|_| ObjectError::Layout)?)
            .map(Cell::get)
            .ok_or(ObjectError::Layout)
    };
    let value = match constant {
        ncl_ir::Constant::Package(name) => {
            return runtime
                .find_package(ctx, name)
                .ok_or_else(|| RuntimeError::Native(format!("package literal not found: {name}")));
        }
        ncl_ir::Constant::Fixnum(value) => Word::fixnum(*value),
        ncl_ir::Constant::Character(value) => Word::character(*value),
        // `FunctionEntry` is resolved by `Runtime::make_constants` before it
        // ever reaches this helper; NIL is a harmless fallback here.
        ncl_ir::Constant::Nil | ncl_ir::Constant::FunctionEntry(_) => Word::NIL,
        ncl_ir::Constant::T => Word::TRUE,
        // check-added-lines: allow(unbound) IR explicitly represents this sentinel.
        ncl_ir::Constant::Unbound => Word::UNBOUND,
        ncl_ir::Constant::Object(index) => resolved(index)?,
        ncl_ir::Constant::HeldObject { identity } => literal_objects
            .get(identity)
            .ok_or(ObjectError::Layout)?
            .get(),
        ncl_ir::Constant::LiteralObject { identity, value } => {
            if let Some(object) = literal_objects.get(identity) {
                object.get()
            } else {
                let object = resolved(value)?;
                literal_objects.insert(*identity, HeapRootedWord::new(ctx, object)?);
                object
            }
        }
        ncl_ir::Constant::StringBytes(bytes) => {
            let text = std::str::from_utf8(bytes).map_err(|_| ObjectError::Layout)?;
            make_string(ctx, runtime, &text.chars().collect::<Vec<_>>())?
        }
        ncl_ir::Constant::Structure { kind, elements } => {
            resolve_structure_constant(ctx, runtime, kind, elements, &resolved)?
        }
        ncl_ir::Constant::DoubleFloat(value) => make_double(ctx, runtime, *value)?.as_word(),
        ncl_ir::Constant::SingleFloat(value) => {
            make_double(ctx, runtime, f64::from(*value))?.as_word()
        }
        ncl_ir::Constant::Symbol { package, name } => {
            let package_word = runtime
                .find_package(ctx, package)
                .ok_or(ObjectError::Layout)?;
            Package::from_word(package_word)
                .intern(ctx, runtime, name)
                .and_then(|(symbol, _)| ncl_object::cell_symbol(ctx, symbol))?
        }
        ncl_ir::Constant::UninternedSymbol { identity, name } => {
            crate::uninterned_symbols::resolve(ctx, runtime, *identity, name, uninterned_symbols)?
        }
        ncl_ir::Constant::Bignum { negative, limbs } => {
            make_bignum_from_limbs(ctx, runtime, *negative, limbs)?.as_word()
        }
        ncl_ir::Constant::Ratio {
            numerator,
            denominator,
        } => make_ratio(ctx, runtime, resolved(numerator)?, resolved(denominator)?)?.as_word(),
        ncl_ir::Constant::Complex { real, imaginary } => {
            make_complex(ctx, runtime, resolved(real)?, resolved(imaginary)?)?.as_word()
        }
    };
    Ok(value)
}

fn resolve_structure_constant(
    ctx: &mut ThreadContext,
    runtime: &ObjectRuntime,
    kind: &ncl_ir::StructureKind,
    elements: &[ncl_ir::ConstantIndex],
    resolved: &impl Fn(&ncl_ir::ConstantIndex) -> Result<Word, ObjectError>,
) -> Result<Word, ObjectError> {
    let values = || {
        elements
            .iter()
            .map(resolved)
            .collect::<Result<Vec<_>, ObjectError>>()
    };
    match kind {
        ncl_ir::StructureKind::List => {
            let Some((tail, cars @ [_, ..])) = elements.split_last() else {
                return Err(ObjectError::Layout);
            };
            cars.iter().rev().try_fold(resolved(tail)?, |list, car| {
                make_cons(ctx, runtime, resolved(car)?, list)
            })
        }
        ncl_ir::StructureKind::SimpleVector => make_simple_vector(ctx, runtime, &values()?),
        ncl_ir::StructureKind::GlobalFunction => {
            let [name] = values()?[..] else {
                return Err(ObjectError::Layout);
            };
            let function = ncl_object::symbol_function(ctx, name)?;
            if !matches!(
                ncl_object::classify_object(ctx, function),
                ncl_object::ObjectRef::Function(_) | ncl_object::ObjectRef::Closure(_)
            ) {
                return Err(ObjectError::Unbound);
            }
            Ok(function)
        }
        ncl_ir::StructureKind::Pathname => {
            let [namestring] = values()?[..] else {
                return Err(ObjectError::Layout);
            };
            let length = ncl_object::string_length(ctx, namestring)?;
            let text = (0..length)
                .map(|index| ncl_object::string_ref(ctx, namestring, index))
                .collect::<Result<String, _>>()?;
            ncl_lib_pathnames::from_host_path(ctx, runtime, std::path::Path::new(&text))
        }
        ncl_ir::StructureKind::SpecializedArray { element_type } => {
            let element_type = runtime_specialized_array_element_type(*element_type);
            if element_type == ArrayElementType::Nil {
                let default = element_type.default_initial_element();
                return make_filled_vector(ctx, runtime, element_type, elements.len(), default);
            }
            make_specialized_array(ctx, runtime, element_type, &values()?)
        }
        ncl_ir::StructureKind::Array {
            dimensions,
            element_type,
        } => resolve_general_array(ctx, runtime, dimensions, *element_type, &values()?),
    }
}

const fn runtime_specialized_array_element_type(
    element_type: ncl_ir::SpecializedArrayElementType,
) -> ArrayElementType {
    match element_type {
        ncl_ir::SpecializedArrayElementType::Bit => ArrayElementType::Bit,
        ncl_ir::SpecializedArrayElementType::Character => ArrayElementType::Character,
        ncl_ir::SpecializedArrayElementType::BaseChar => ArrayElementType::BaseChar,
        ncl_ir::SpecializedArrayElementType::Fixnum => ArrayElementType::Fixnum,
        ncl_ir::SpecializedArrayElementType::Signed => ArrayElementType::Signed,
        ncl_ir::SpecializedArrayElementType::Unsigned => ArrayElementType::Unsigned,
        ncl_ir::SpecializedArrayElementType::SingleFloat => ArrayElementType::SingleFloat,
        ncl_ir::SpecializedArrayElementType::DoubleFloat => ArrayElementType::DoubleFloat,
        ncl_ir::SpecializedArrayElementType::Nil => ArrayElementType::Nil,
    }
}

const fn runtime_array_element_type(element_type: ncl_ir::ArrayElementType) -> ArrayElementType {
    match element_type {
        ncl_ir::ArrayElementType::T => ArrayElementType::T,
        ncl_ir::ArrayElementType::Bit => ArrayElementType::Bit,
        ncl_ir::ArrayElementType::Character => ArrayElementType::Character,
        ncl_ir::ArrayElementType::BaseChar => ArrayElementType::BaseChar,
        ncl_ir::ArrayElementType::Fixnum => ArrayElementType::Fixnum,
        ncl_ir::ArrayElementType::Signed => ArrayElementType::Signed,
        ncl_ir::ArrayElementType::Unsigned => ArrayElementType::Unsigned,
        ncl_ir::ArrayElementType::SingleFloat => ArrayElementType::SingleFloat,
        ncl_ir::ArrayElementType::DoubleFloat => ArrayElementType::DoubleFloat,
        ncl_ir::ArrayElementType::Nil => ArrayElementType::Nil,
    }
}

fn resolve_general_array(
    ctx: &mut ThreadContext,
    runtime: &ObjectRuntime,
    dimensions: &[usize],
    element_type: ncl_ir::ArrayElementType,
    values: &[Word],
) -> Result<Word, ObjectError> {
    let element_type = runtime_array_element_type(element_type);
    let total = dimensions
        .iter()
        .try_fold(1_usize, |size, dimension| size.checked_mul(*dimension))
        .ok_or(ObjectError::Layout)?;
    if total != values.len() {
        return Err(ObjectError::Layout);
    }
    ncl_object::with_roots(ctx, values, |ctx, rooted_values| {
        let initial_element = rooted_values
            .first()
            .map_or_else(|| default_array_element(element_type), |value| **value);
        let array = make_array(
            ctx,
            runtime,
            dimensions,
            ArrayOptions {
                element_type,
                initial_element,
                adjustable: false,
                fill_pointer: None,
                displaced_to: None,
                displaced_index_offset: 0,
            },
        )?;
        if element_type != ArrayElementType::Nil {
            for (index, value) in rooted_values.iter().copied().enumerate() {
                array_row_major_set(ctx, array, index, *value)?;
            }
        }
        Ok(array)
    })
}

const fn default_array_element(element_type: ArrayElementType) -> Word {
    match element_type {
        ArrayElementType::Bit
        | ArrayElementType::Fixnum
        | ArrayElementType::Signed
        | ArrayElementType::Unsigned => Word::fixnum(0),
        ArrayElementType::Character | ArrayElementType::BaseChar | ArrayElementType::Nil => {
            Word::character(0)
        }
        ArrayElementType::T | ArrayElementType::SingleFloat | ArrayElementType::DoubleFloat => {
            Word::NIL
        }
    }
}

#[cfg(test)]
mod failure_tests;

#[cfg(test)]
mod reference_tests;

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::collections::{BTreeMap, HashMap};

    use ncl_arrays::array_element_type;
    use ncl_ir::{
        ArrayElementType as IrArrayElementType, Constant, ConstantIndex, Function, FunctionId,
        StructureKind,
    };
    use ncl_object::{ArrayElementType, HeapRootedWord, array_dimensions, simple_vector_ref};

    use super::resolve_constant;
    use crate::Runtime;

    #[test]
    fn constants_that_cannot_be_built_are_reported() {
        let structure = |kind, elements: &[u32]| Constant::Structure {
            kind,
            elements: elements.iter().copied().map(ConstantIndex).collect(),
        };
        let array = |dimensions, elements: &[u32]| {
            let element_type = IrArrayElementType::T;
            structure(
                StructureKind::Array {
                    dimensions,
                    element_type,
                },
                elements,
            )
        };
        let absent = ConstantIndex(9);
        let present = ConstantIndex(0);
        let rejected = [
            Constant::Package("NO-SUCH-PACKAGE".to_owned()),
            Constant::Object(absent),
            Constant::HeldObject { identity: 1 },
            Constant::LiteralObject {
                identity: 1,
                value: absent,
            },
            Constant::StringBytes(vec![0xff]),
            Constant::Symbol {
                package: "NO-SUCH-PACKAGE".to_owned(),
                name: "NAME".to_owned(),
            },
            Constant::Ratio {
                numerator: absent,
                denominator: present,
            },
            Constant::Ratio {
                numerator: present,
                denominator: absent,
            },
            Constant::Complex {
                real: absent,
                imaginary: present,
            },
            Constant::Complex {
                real: present,
                imaginary: absent,
            },
            structure(StructureKind::List, &[9]),
            structure(StructureKind::List, &[0]),
            structure(StructureKind::List, &[0, 9]),
            structure(StructureKind::List, &[9, 0]),
            structure(StructureKind::SimpleVector, &[9]),
            structure(StructureKind::GlobalFunction, &[9]),
            structure(StructureKind::Pathname, &[9]),
            array(vec![1], &[9]),
            structure(StructureKind::GlobalFunction, &[]),
            structure(StructureKind::GlobalFunction, &[0]),
            structure(StructureKind::Pathname, &[]),
            structure(StructureKind::Pathname, &[0]),
            array(vec![usize::MAX, 2], &[0]),
            array(vec![2], &[0]),
        ];
        let accepted = Runtime::new().map(|mut runtime| {
            rejected.iter().position(|constant| {
                resolve_constant(
                    &mut runtime.context,
                    &runtime.object,
                    constant,
                    &[Cell::new(ncl_object::Word::fixnum(1))],
                    &mut HashMap::new(),
                    &mut HashMap::new(),
                )
                .is_ok()
            })
        });
        // check-added-lines: allow(panic) test-only assertions
        assert!(matches!(accepted, Ok(None)), "{accepted:?}");
    }

    #[test]
    fn general_array_constants_cover_element_types_and_empty_defaults() -> Result<(), String> {
        let mut runtime = Runtime::new().map_err(|error| format!("runtime: {error:?}"))?;
        let array = |element_type, index| Constant::Structure {
            kind: StructureKind::Array {
                dimensions: vec![1],
                element_type,
            },
            elements: vec![ConstantIndex(index)],
        };
        let empty_array = |element_type| Constant::Structure {
            kind: StructureKind::Array {
                dimensions: vec![0],
                element_type,
            },
            elements: Vec::new(),
        };
        let function = Function {
            id: FunctionId(0),
            name: "general-array-element-types".to_owned(),
            params: Vec::new(),
            return_types: Vec::new(),
            blocks: Vec::new(),
            locals: Vec::new(),
            constants: vec![
                Constant::Character(u32::from('A')),
                Constant::Fixnum(1),
                Constant::Character(u32::from('B')),
                Constant::Character(u32::from('C')),
                Constant::Fixnum(7),
                Constant::Fixnum(-8),
                Constant::Fixnum(3),
                Constant::SingleFloat(1.25),
                Constant::DoubleFloat(2.5),
                array(IrArrayElementType::T, 0),
                array(IrArrayElementType::Bit, 1),
                array(IrArrayElementType::Character, 2),
                array(IrArrayElementType::BaseChar, 3),
                array(IrArrayElementType::Fixnum, 4),
                array(IrArrayElementType::Signed, 5),
                array(IrArrayElementType::Unsigned, 6),
                array(IrArrayElementType::SingleFloat, 7),
                array(IrArrayElementType::DoubleFloat, 8),
                empty_array(IrArrayElementType::T),
                empty_array(IrArrayElementType::Fixnum),
            ],
            handler_regions: Vec::new(),
            debug: Vec::new(),
        };
        let table = runtime
            .evaluation()
            .make_constants(
                &function,
                &BTreeMap::new(),
                &mut HashMap::new(),
                &mut HashMap::new(),
            )
            .map_err(|error| format!("constants: {error:?}"))?;
        let table = HeapRootedWord::new(&runtime.context, table)
            .map_err(|error| format!("root table: {error:?}"))?;
        let element_types = [
            ArrayElementType::T,
            ArrayElementType::Bit,
            ArrayElementType::Character,
            ArrayElementType::BaseChar,
            ArrayElementType::Fixnum,
            ArrayElementType::Signed,
            ArrayElementType::Unsigned,
            ArrayElementType::SingleFloat,
            ArrayElementType::DoubleFloat,
        ];
        for (index, expected) in element_types.into_iter().enumerate() {
            let array = simple_vector_ref(&runtime.context, table.get(), index + 9)
                .map_err(|error| format!("array {index}: {error:?}"))?;
            // check-added-lines: allow(panic) test-only assertions
            assert_eq!(
                array_element_type(&runtime.context, array)
                    .map_err(|error| format!("array element type {index}: {error:?}"))?,
                expected
            );
            // check-added-lines: allow(panic) test-only assertions
            assert_eq!(
                array_dimensions(&runtime.context, array)
                    .map_err(|error| format!("array dimensions {index}: {error:?}"))?,
                vec![1]
            );
        }
        assert_empty_array_constants(&runtime, &table)
    }

    fn assert_empty_array_constants(
        runtime: &Runtime,
        table: &HeapRootedWord,
    ) -> Result<(), String> {
        for (index, expected) in [ArrayElementType::T, ArrayElementType::Fixnum]
            .into_iter()
            .enumerate()
        {
            let array = simple_vector_ref(&runtime.context, table.get(), index + 18)
                .map_err(|error| format!("empty array {index}: {error:?}"))?;
            // check-added-lines: allow(panic) test-only assertions
            assert_eq!(
                array_element_type(&runtime.context, array)
                    .map_err(|error| format!("empty array element type {index}: {error:?}"))?,
                expected
            );
            // check-added-lines: allow(panic) test-only assertions
            assert_eq!(
                array_dimensions(&runtime.context, array)
                    .map_err(|error| format!("empty array dimensions {index}: {error:?}"))?,
                vec![0]
            );
        }
        Ok(())
    }
}
